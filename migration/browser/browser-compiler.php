<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T, Identifier, Name};

require_once __DIR__.'/browser-ops.php';

final class BrowserCompiler
{
    use BrowserOperations;
    public bool $known = false;
    private int $dialogIndex=0;
    private int $readIndex=0;
    private string $repeat;
    private string $checker;
    private array $objects;
    private ?string $page;
    private bool $canCheck;
    private array $fakes;
    private array $setup;
    private ?bool $frontend;
    private array $routes=[];
    private bool $roles;
    private bool $platform=false;
    private bool $cleanup;
    private array $literals;

    public function bind(string $name, E $value): void
    {
        $this->literals[$name] = $value;
    }

    private function argument(E $value): E
    {
        if ($value instanceof E\ClassConstFetch && $this->pages) return $this->pages->constantArgument($value);
        return !$value->getAttribute('pageString') && $value instanceof E\Variable && is_string($value->name)
            ? ($this->literals[$value->name] ?? $value) : $value;
    }

    // Dataset literals belong to the caller. Resolve them before entering
    // a page method, whose parameter names have their own scope.
    private function pageArguments(E $step, bool $action): E
    {
        if (!$step instanceof E\MethodCall) return $step;
        $call=clone $step;
        $call->args=[];
        $bindings=[];
        foreach ($step->args as $arg) {
            must($arg instanceof PhpParser\Node\Arg,$step,'unsupported page argument');
            $copy=clone $arg;
            $copy->value=$this->argument($arg->value);
            $expr=$copy->value;
            if ($expr instanceof E\Variable || called($expr,['base64_encode']) ||
                ($expr instanceof E\MethodCall && $expr->name instanceof Identifier) ||
                ($expr instanceof E\Cast\Double && (string)$step->name==='assertFooterAmount') || $expr instanceof E\PropertyFetch ||
                $expr instanceof E\ArrayDimFetch || $expr instanceof E\Cast\Int_ || $expr instanceof E\Cast\String_ ||
                $expr instanceof E\StaticCall || $expr instanceof E\ClassConstFetch ||
                $expr instanceof E\BinaryOp\Concat || $expr instanceof S\InterpolatedString) {
                $id=$action ? '_page_string_'.count($bindings) : '_read_argument_'.$this->readIndex++;
                $copy->value=new E\Variable($id,['pageString'=>$id]);
                if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name &&
                    $expr->name instanceof Identifier && strtolower((string)$expr->name)!=='class') {
                    $copy->value->setAttribute('constantOwner',(string)$expr->class->getAttribute('resolvedName',$expr->class));
                }
                $bindings[$id]=[$expr,$copy->value];
            }
            $call->args[]=$copy;
        }
        if ($bindings) $call->setAttribute('pageBindings',$bindings);
        return $call;
    }

    public function __construct(private ?BrowserPages $pages, public readonly bool $preserveInactive=false)
    {
    }

    public function lifecycle(array $tree): array
    {
        [$before,$after,$this->repeat,$this->checker] = file(__DIR__.'/../known.txt',FILE_IGNORE_NEW_LINES);
        foreach ($tree as $i=>$stmt) {
            if ($stmt instanceof T\Expression && fingerprint($stmt->expr)===$before &&
                ($tree[$i+1] ?? null) instanceof T\Expression && fingerprint($tree[$i+1]->expr)===$after) {
                $this->known = true;
                array_splice($tree,$i,2);
                break;
            }
        }
        return $tree;
    }

    public function repetition(E\MethodCall $node): void
    {
        [$times] = argsOf($node,1);
        must(($times instanceof S\Int_ && $times->value===1) ||
            ($this->known && fingerprint($times)===$this->repeat && (getenv('BENCH_COPIES')?:'1')==='1'),
            $node,'dataset or repetition');
    }

    private function recordRoute(?string $path): void
    {
        if ($path!==null && preg_match('~^/(?!api(?:/|$))[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)*$~D',$path)) {
            $this->routes[$path]=true;
        }
    }

    public function begin(array $hooks, E\Closure $body, array $cleanup): array
    {
        $this->page = null;
        $this->objects = [];
        $this->setup = [];
        $this->routes = [];
        $this->fakes = ['mail'=>false,'queue'=>false,'http'=>false,'storage'=>[],'bus'=>[]];
        $this->roles = false;
        $this->platform=false;
        $this->frontend = null;
        $this->scope();

        // Only page handles live in Rust. Ordinary $this properties stay on
        // the Laravel context, including Eloquent models created by hooks.
        $properties = [];
        foreach ($hooks as $hook) foreach ($hook as $stmt) {
            $x = $stmt instanceof T\Expression ? $stmt->expr : null;
            if (!$x instanceof E\Assign || !called($x->expr,['visit'])) continue;
            $target = $x->var;
            if ($target instanceof E\PropertyFetch && $target->var instanceof E\Variable &&
                $target->var->name==='this' && $target->name instanceof Identifier) {
                $properties[(string)$target->name] = true;
            }
        }
        if (!$properties) return [$hooks,$body,$cleanup];
        $rewrite = new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),
            new BrowserScope($properties));
        return [array_map($rewrite->traverse(...),$hooks),$rewrite->traverse([$body])[0],
            array_map($rewrite->traverse(...),$cleanup)];
    }

    public function sharedPage(): bool
    {
        return str_starts_with($this->page ?? '', '@property:');
    }

    public function scope(bool $cleanup = false): void
    {
        if (!$this->sharedPage()) $this->page = null;
        $this->handles = $this->objects = $this->literals = [];
        $this->canCheck = false;
        $this->cleanup = $cleanup;
    }

    // A PHP helper receives the same browser handles under its own parameter
    // names. Keep the driver and operation flags, but hide all caller locals.
    public function browserArgument(E $arg): ?array
    {
        if (!$arg instanceof E\Variable || !is_string($arg->name)) return null;
        if ($arg->name===$this->page) return ['Pest\Browser\Api\PendingAwaitablePage'=>true];
        return $this->objects[$arg->name][0] ?? null;
    }

    public function enterHelper(array $aliases): array
    {
        $saved=[$this->page,$this->objects,$this->handles,$this->literals,$this->canCheck];
        $this->page=null;
        $this->scope($this->cleanup);
        foreach ($aliases as $parameter=>$source) {
            if ($source===$saved[0]) $this->page=$parameter;
            else $this->objects[$parameter]=$saved[1][$source];
        }
        return $saved;
    }

    public function leaveHelper(array $saved): void
    {
        [$this->page,$this->objects,$this->handles,$this->literals,$this->canCheck]=$saved;
    }

    private function constructPage(E\New_ $new, callable $input, array &$lines): array
    {
        return $this->pages->construct($new,$this->page,function (E $arg) use ($input,&$lines): E {
            $arg=$this->argument($arg);
            if ($arg instanceof S\String_) return $arg;
            $id='_page_property_'.$this->readIndex++;
            $property=new E\Variable($id,['pageString'=>$id]);
            $this->bindArguments([$id=>[$arg,$property]],$input,$lines);
            return $property;
        });
    }

    public function poll(E $x): ?array
    {
        if (!$x instanceof E\MethodCall) return null;
        $root=$x->var;
        while ($root instanceof E\MethodCall) $root=$root->var;
        if ($root instanceof E\Variable && is_string($root->name) && isset($this->objects[$root->name])) {
            $object=$this->objects[$root->name];
        } elseif ($root instanceof E\New_ && $this->pages?->recognizes($root)) {
            $object=$this->pages->construct($root,$this->page);
        } else return null;
        $poll=$this->pages->backendPoll($object,$x);
        if (!$poll) return null;
        must(!$root instanceof E\New_ || count($root->args)===1 || $x->var instanceof E\MethodCall,
            $root,'bind the constructed page before polling');
        // The fluent prefix runs once, even when the probe retries.
        return [...$poll,$x->var instanceof E\MethodCall ? $x->var : null];
    }

    private function visibleProbe(array $poll, callable $input): string
    {
        [$selector,$timeout,$delay]=$poll;
        $setup='';
        if ($selector instanceof S\String_) {
            $query=quoteRs(lit($selector));
        } else {
            $this->usesOperations=true;
            $setup='let query=browser_string('.$input($selector).')?; ';
            $query='&query';
        }
        return '{ '.$setup.'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); loop { '.
            'if browser.first_visible(&page,'.$query.').await { break true; } '.
            'tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; '.
            'if std::time::Instant::now() >= deadline { break false; } } }';
    }

    private function scriptProbe(array $loop, callable $input, bool $untilZero=false): string
    {
        $this->usesOperations=true;
        [$source,$timeout,$delay,$immediate,$negative]=$loop;
        $condition=$untilZero ? 'Zero' : ($negative ? 'Falsy' : 'Truthy');
        return 'browser_poll_script(&page,browser_string('.$input($source).')?,'.$timeout.','.$delay.','.
            ($immediate ? 'true' : 'false').',ScriptCondition::'.$condition.').await?';
    }

    public function readsVisit(E $x): bool
    {
        return $x instanceof E\MethodCall && $x->name instanceof Identifier && called($x->var,['visit']) &&
            in_array((string)$x->name,[...self::READS,'url'],true);
    }

    private function pageRead(E\MethodCall $read, callable $value): string
    {
        if ($loop=$read->getAttribute('servicedProbe')) {
            [$source,$task,$timeout,$delay,$capture,$text]=$loop;
            $script='browser_script(&page, source.clone()).await?';
            $test=$text ? 'let observed=browser_trim(Text(('.$script.').concat_bytes()?))?; '.
                'if observed != text("") { break observed; }' : 'if ('.$script.').truthy() { break; }';
            return '{ let source=browser_string('.$value($source).')?; '.
                'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); loop { '.
                $test.' let _='.$value($task).'; tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; '.
                'if std::time::Instant::now()>=deadline { '.$this->screenshot($capture).
                ' return Err("script timed out at PHP line '.$read->getStartLine().'".into()); } } }';
        }
        if ($loop=$read->getAttribute('scriptLoop')) return 'Bool('.$this->scriptProbe($loop,$value).')';
        if ($poll=$read->getAttribute('optionalVisibility')) {
            $out=[];
            if ($steps=$read->getAttribute('beforeProbe')) $this->emitSteps($steps,$out,$value,true);
            return '{ '.implode(' ',$out).' Bool('.$this->visibleProbe($poll,$value).') }';
        }
        must(in_array((string)$read->name,self::READS,true),$read,'unsupported page read');
        $setup='';
        $target=$this->stepTarget($read,$value,$setup);
        $expression=$this->readOperation($read,$target,$value);
        if ($setup!=='') $expression='{ '.$setup.$expression.' }';
        if ($steps=$read->getAttribute('beforeCount')) {
            $lines=[];
            [$setup]=$this->emitSteps($steps,$lines,$value,true);
            $expression='{ '.implode(' ',$setup).' '.$expression.' }';
        }
        if ($poll=$read->getAttribute('readWait')) {
            [$selector,$timeout,$delay]=$poll;
            $setup='';
            if ($selector instanceof S\String_) {
                $target=quoteRs(lit($selector));
            } else {
                $setup='let query=browser_string('.$value($selector).')?; ';
                $target='&query';
            }
            $expression='{ '.$setup.'browser.poll_visibility(&page, '.$target.', '.$timeout.', '.$delay.').await; '.
                'browser.assert_visibility(&page, '.$target.', true).await; '.$expression.' }';
        }
        if ($line=$read->getAttribute('requiredScript')) {
            $expression='{ let observed='.$expression.'; if matches!(&observed, Null) { return Err('.
                quoteRs('Missing script result at PHP line '.$line).'.into()); } observed }';
        }
        if ($read->getAttribute('trimCells')) return 'browser_trim_cells('.$expression.', '.
            ($read->hasAttribute('nonemptyCells') ? 'true' : 'false').')?';
        $expression=match ($read->getAttribute('pageCast')) {
            'bool'=>'Bool(('.$expression.').truthy())',
            'string'=>'Text(('.$expression.').concat_bytes()?)',
            'int'=>'Int(('.$expression.').number()? as i64)',
            default=>$expression,
        };
        if ($read->hasAttribute('splitScript')) {
            return 'browser_split_list('.$expression.', '.quoteRs($read->getAttribute('splitScript')).')?';
        }
        return $read->getAttribute('trimText') ? 'browser_trim('.$expression.')?' : $expression;
    }

    private function bindArguments(array $bindings, callable $input, array &$out): void
    {
        foreach ($bindings as $id=>[$expr,$binding]) {
            $out[]='let '.$id.' = '.$input($expr).';';
            if ($kind=$binding->getAttribute('numericBinding')) {
                $pattern=match($kind) {
                    'int'=>'Int(_)', 'route'=>'Int(_) | Text(_)', 'float'=>'Int(_) | Float(_)',
                };
                $out[]='if !matches!(&'.$id.', '.$pattern.') { return Err("expected '.$kind.' page parameter".into()); }';
                continue;
            }
            if ($binding->hasAttribute('amountBinding')) {
                $out[]='let _='.$id.'.number()?;';
                continue;
            }
            if ($type=$binding->getAttribute('pageModel')) {
                $test=new E\Instanceof_($binding,$type);
                $out[]='if !('.$input($test).').truthy() { return Err("unexpected page model type".into()); }';
                continue;
            }
            $pattern=$binding->hasAttribute('nullableBinding') ? 'Text(_) | Null' : 'Text(_)';
            $out[]='if !matches!(&'.$id.', '.$pattern.') { return Err("expected string page parameter".into()); }';
        }
    }

    public function value(E $x, callable $value, callable $invoke, array &$lines): ?string
    {
        if ($mode=$x->getAttribute('amountComparison')) {
            $expected=$mode==='amountPair' ? '(browserFooterAmount($args[1], "mixed") ?? 0.0)' : '$args[1]';
            return $invoke('abs(browserFooterAmount($args[0], "mixed") - '.$expected.') < 0.005',
                ['text(&observed)','expected.clone()']);
        }
        if ($x->hasAttribute('footerRead')) {
            $this->usesOperations=true;
            return $invoke('browserFooterAmount($args[0], $args[1])',
                ['browser_script(&page, source.clone()).await?','text('.quoteRs($x->getAttribute('footerRead')).')']);
        }
        if ($required=$x->getAttribute('requiredString')) {
            return '({ let supplied='.$value($required[0]).'; if matches!(&supplied, Null) { return Err('.
                quoteRs($required[1]).'.into()); } supplied })';
        }
        if ($read=$x->getAttribute('expectationRead')) return $this->pageRead($read,$value);
        if ($option=$x->getAttribute('pageOption')) {
            $this->usesOperations=true;
            return 'browser_option_label('.$value($option[0]).','.$option[1].')?';
        }
        if ($arg=$x->getAttribute('pageJson')) {
            $this->usesOperations=true;
            return 'text(&serde_json::to_string(&browser_string('.$value($arg).')?)?)';
        }
        if ($count=$x->getAttribute('pageCountText')) return 'text(&('.$count.').to_string())';
        if ($id=$x->getAttribute('pageString')) return $id.'.clone()';
        $x=$this->unwrapLocator($x);
        $object=null;
        $prefix=[];
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier) {
            $root=$x->var;
            while ($root instanceof E\MethodCall && $root->name instanceof Identifier) {
                array_unshift($prefix,$root);
                $root=$root->var;
            }
            if ($root instanceof E\Variable && is_string($root->name)) {
                $object=$this->objects[$root->name] ?? null;
            } elseif ($root instanceof E\New_ && $this->pages?->recognizes($root)) {
                $object=$this->constructPage($root,$value,$lines);
            }
        }
        if ($object!==null) {
            if ($prefix) {
                $actions=$this->pages->expand($object,array_map(fn($step)=>$this->pageArguments($step,true),$prefix),true);
                $out=[];
                [$setup,$checks]=$this->emitSteps($actions,$out,$value,true);
                array_push($lines,...$setup);
                if ($checks) $lines[]='_checks.set(_checks.get() + '.$checks.');';
            }
            $call=$this->pageArguments($x,false);
            $read=$this->pages->read($object,$call,numeric:true);
            $this->bindArguments($call->getAttribute('pageBindings',[]),$value,$lines);
            if ($condition=$read->getAttribute('conditionRead')) return 'Bool('.$condition.')';
            $result=$this->pageRead($read,$value);
            if ($read->hasAttribute('strictTrue')) return 'Bool(matches!('.$result.', Bool(true)))';
            if ($read->hasAttribute('cellIndex')) return '('.$result.').get(&Int('.$read->getAttribute('cellIndex').'))?';
            if ($read->hasAttribute('ungroup')) {
                return 'text(&browser_string('.$result.')?.replace([\'.\', \' \', \'\\u{a0}\'], ""))';
            }
            if ($mode=$read->getAttribute('numericRead')) {
                return $invoke('browserNumber($args[0], $args[1])',[$result,'text('.quoteRs($mode).')']);
            }
            return $result;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            in_array((string)$x->name,self::READS,true) && ($target=$this->handle($x->var))!==null) {
            return $this->readOperation($x,$target,$value);
        }
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || $this->handle($x->var)!=='tab') return null;
        if ((string)$x->name==='url') {
            argsOf($x,0);
            return 'text(&page.url())';
        }
        return null;
    }

    public function fake(E $x): bool
    {
        if (!$x instanceof E\StaticCall || !$x->name instanceof Identifier || (string)$x->name!=='fake') return false;
        must(!$this->visited(),$x,'late browser fake');
        return browserFake($x,$this->fakes);
    }

    public function rememberSetup(array $lines): void
    {
        array_push($this->setup,...$lines);
    }

    public function hasFake(string $facade): bool
    {
        return !empty($this->fakes[strtolower($facade)]);
    }

    public function visited(): bool
    {
        return $this->frontend!==null;
    }

    // Return null to delegate a Laravel/Pest statement to the shared compiler.
    public function action(E $x, callable $value, array $variables): ?array
    {
        $page = &$this->page;
        $objects = &$this->objects;
        $canCheck = &$this->canCheck;
        $frontend = &$this->frontend;
        $roles = &$this->roles;
        $pages = $this->pages;
        $hook = $this->known;
        $out = [];
        if ($hook && $x instanceof E\Assign && fingerprint($x)===$this->checker){
            $canCheck=true;return [[],0];
        }
        if ($canCheck && $x instanceof E\FuncCall && $x->name instanceof E\Variable && $x->name->name==='check'){
            [$num]=argsOf($x,1);
            must($num instanceof S\Int_ && $num->value>=0,$x,"expected literal count");
            $n=$num->value;
            $out[]='browser.assert_sent::<Message>("Receipt", '.$n.');';
            $out[]='browser.assert_queued::<Message>("Receipt", '.$n.');';
            $out[]='browser.assert_pushed::<GeneratePdf>("GeneratePdf", '.$n.');';
            return [$out,3];
        }
        $dest=null;
        if ($x instanceof E\Assign){
            if (!$x->var instanceof E\Variable || !is_string($x->var->name)) return null;
            must(!isset($this->literals[$x->var->name]),$x,'reassigned dataset argument');
            must(!in_array($x->var->name,['this','check'],true) && $x->var->name!==$page && !isset($objects[$x->var->name]),$x,'reassigned page handle');
            $dest=$x->var->name;$x=$x->expr;
        }
        $x=$this->unwrapLocator($x);
        $input = function(E $arg) use ($value,&$out): string { return $value($arg,$out); };
        if ($dest!==null && $this->readsVisit($x)) return null;
        if ($dest!==null && $x instanceof E\MethodCall && ($handle=$this->handle($x))!==null) {
            must(!isset($variables[$dest]),$x,'ambiguous locator assignment');
            $this->handles[$dest]=$handle;
            return [[],0];
        }
        if ($dest!==null) unset($this->handles[$dest]);
        if ($dest===null && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
            ($target=$this->handle($x->var))!==null && $target!=='tab') {
            $out[]=$this->operation($x,$target,$input);
            return [$out,(int)str_starts_with((string)$x->name,'assert')];
        }
        if (browserContextCall($x) && (string)$x->name==='waitForBrowserText') {
            $args=argsOf($x,count($x->args));
            must($dest===null && count($args)>=2 && count($args)<=3 && $page!==null &&
                $args[0] instanceof E\Variable && $args[0]->name===$page,$x,'expected current browser page');
            $seconds=$this->argument($args[2] ?? new S\Int_(15));
            must(($seconds instanceof S\Int_ || $seconds instanceof S\Float_) &&
                $seconds->value>=0.001 && $seconds->value<=3600,$x,'invalid browser text timeout');
            $this->usesOperations=true;
            $out[]='browser_wait_text(&page, browser_string('.$input($args[1]).')?, '.(int)round($seconds->value*1000).').await?;';
            return [$out,0];
        }
        if (browserContextCall($x) && (string)$x->name==='parkBrowserPage') {
            [$screen]=argsOf($x,1);
            must($dest===null && $frontend && $screen instanceof E\Variable && $screen->name===$page,$x,'expected current frontend page');
            return [['browser.goto_frontend(&page, "/api/auth/csrf").await;'],0];
        }
        if (browserContextCall($x) && (string)$x->name==='browsingAsGuest') {
            argsOf($x,0);
            must(!$this->visited() && $dest===null && browserRoleSource()!==null,$x,'expected a fresh guest page');
            return null; // Run the fixture hook through the trusted PHP context.
        }
        if (browserContextCall($x) && (str_starts_with((string)$x->name,'browsingAs') ||
            in_array((string)$x->name,['signInThroughFrontend','signInThroughFrontendUi'],true))) {
            must($frontend && ($dest===null || ($dest!==$page && !isset($objects[$dest]))),$x,'expected frontend role assignment');
            $platform=(string)$x->name==='browsingAsPlatformStaff';
            must(!$roles || $this->platform===$platform,$x,'mixed platform and customer roles');
            $this->platform=$platform;
            if (!$roles) {
                $out[]=getenv('LARAVEL_TEST_BROWSER_ROLES')
                    ? 'mod browser_roles { include!(env!("LARAVEL_TEST_BROWSER_ROLES")); }'
                    : 'mod browser_roles { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/browser_roles.rs")); }';
                $roles = true;
            }
            $role=browserRole($x,$page);
            if (str_starts_with($role[0],'signIn')) must($dest===null,$x,'sign-in returns the existing page');
            must($dest===null || !isset($variables[$dest]) || getenv('LARAVEL_TEST_ROLE_MODELS')==='before',
                $x,'reassigned role target');
            return [$out,0,'role'=>[$dest,$role]];
        }
        if ($dest===null && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
            $this->handle($x->var)==='tab' && !($x->var instanceof E\Variable && $x->var->name===$page)) {
            $out[]=$this->operation($x,'tab',$input);
            return [$out,(int)str_starts_with((string)$x->name,'assert')];
        }
        $chain=[];
        while($x instanceof E\MethodCall || $x instanceof E\PropertyFetch){
            must($x->name instanceof Identifier,$x,"dynamic method");
            array_unshift($chain,$x);$x=$x->var;
        }
        $objectHandle = ($x instanceof E\New_ && $pages?->recognizes($x)) ||
            ($x instanceof E\Variable && is_string($x->name) && isset($objects[$x->name]));
        if (($objectHandle || called($x,['visit'])) && $dest!==null) must(!isset($variables[$dest]),$x,'ambiguous page assignment');
        $properties=[];
        if ($objectHandle) {
            must($chain || $dest!==null,$x,'invalid page object assignment');
            if ($dest!==null && count($chain)===1 && $x instanceof E\Variable && $chain[0] instanceof E\MethodCall &&
                $chain[0]->name instanceof Identifier && $pages->returnsValue($objects[$x->name],$chain[0]) &&
                !$pages->dialogRead($objects[$x->name],$chain[0])) return null;
            $object = $x instanceof E\New_ ? $this->constructPage($x,$input,$out) : $objects[$x->name];
            // Property values belong to the instance, beyond the async block
            // that contains just this chain of actions.
            $properties=$out;
            $out=[];
            $chain = $pages->expand($object,array_map(fn($step)=>$this->pageArguments($step,true),$chain),$dest!==null);
            if ($dest!==null && !($chain && end($chain)->hasAttribute('dialogResult'))) $objects[$dest]=$object;
        }elseif(called($x,['visit'])){
            must(!$this->cleanup && !$this->sharedPage(),$x,'cannot replace shared browser page');
            $this->handles=$objects=[];
            [$url]=argsOf($x,1);
            $url=$this->argument($url);
            $path = frontendVisit($url,$this->pages);
            $this->recordRoute($path);
            must($frontend===null || $frontend===($path!==null),$url,'mixed browser origins');
            if ($frontend===null && array_filter($this->fakes)) {
                $fakes = $this->fakes;
                $extended=$fakes['bus'] || $fakes['queue'];
                $method=$extended ? 'browser_fake_plan' : 'browser_fakes';
                $jobs=$extended ? ', &['.implode(', ',array_map('quoteRs',$fakes['bus'])).'], '.
                    ($fakes['queue'] ? 'true' : 'false') : '';
                $out[]='browser.'.$method.'('.($fakes['mail']?'true':'false').', '.($fakes['http']?'true':'false').
                    ', &['.implode(', ',array_map('quoteRs',$fakes['storage'])).']'.$jobs.');';
            }
            $frontend = $path!==null;
            $out[]='let page = browser.'.($frontend?'visit_frontend':'visit').'('.quoteRs($path ?? pathOf($url,$hook)).').await;';
            $page=$dest;
        }elseif ($page===null || !$x instanceof E\Variable || $x->name!==$page || $dest!==null) {
            return null;
        }else{
            must($chain,$x,'expected page action');
        }
        return $this->emitSteps($chain,$out,$input,$objectHandle,$dest,$properties);
    }

    private function emitSteps(array $chain, array &$out, callable $input, bool $objectHandle,
        ?string $dest=null, array $properties=[]): array
    {
        $checks=0;
        $hook=$this->known;
        $frontend=$this->frontend;
        $guardChecks=[];
        $embedded=0;
        foreach($chain as $call){
            must($call instanceof E\MethodCall,$call,'unsupported page property');
            $method=(string)$call->name;
            if ($read=$call->getAttribute('dialogResult')) {
                must($dest!==null && $call===end($chain) && !$guardChecks,$call,'invalid dialog result');
                $result=$this->pageRead($read,$input);
                $id='_dialog_result_'.$this->dialogIndex++;
                $out=['let '.$id.' = Box::pin(async {',...$out,'Result::Ok('.$result.') }).await?;'];
                return [[...$properties,...$out],$checks,'embedded'=>$embedded,'dialog'=>[$dest,$id]];
            }
            if ($guard=$call->getAttribute('rejectEnabled')) {
                [$probe,$line]=$guard;
                $out[]='assert_eq!('.$this->pageRead($probe,$input).', Bool(false), "enabled at PHP line '.$line.'");';
                $checks++;
                continue;
            }
            if ($guard=$call->getAttribute('strictText')) {
                [$read,$expected,$line]=$guard;
                $out[]='assert_eq!('.$this->pageRead($read,$input).', '.$input($expected).', "page text at PHP line '.$line.'");';
                $checks++;
                continue;
            }
            if ($call->hasAttribute('pageExpectation')) {
                $input($call);
                continue;
            }
            if ($poll=$call->getAttribute('amountPoll')) {
                [$source,$expected,$timeout,$format]=$poll;
                $read=new E\Variable('@footer',['footerRead'=>$format]);
                $out[]='{ let source=browser_string('.$input($source).')?;';
                $out[]='let expected=('.$input($expected).').number()?;';
                $kpi=$call->hasAttribute('kpi');
                if ($kpi) $out[]='let mut seen=Null;';
                $out[]='let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); loop {';
                $current=$input($read);
                if ($kpi) {
                    $out[]='if !matches!(&'.$current.', Null) { seen='.$current.'.clone(); '.
                        'if (seen.number()? - expected).abs() < 0.005 { break; } }';
                    $out[]='tokio::time::sleep(std::time::Duration::from_millis(250)).await;';
                    $out[]='if std::time::Instant::now() >= deadline { return Err(format!("KPI amount timed out at PHP line '.
                        $call->getStartLine().': expected {}, last seen {:?}", expected,seen).into()); } } }';
                    continue;
                }
                $out[]='if !matches!(&'.$current.', Null) && ('.$current.'.number()? - expected).abs() < 0.005 { break; }';
                $out[]='tokio::time::sleep(std::time::Duration::from_millis(200)).await;';
                $out[]='if std::time::Instant::now() >= deadline {';
                $last=$input($read);
                $out[]='let observed=if matches!(&'.$last.', Null) { Null } else {';
                $out[]=$input($read).' };';
                $out[]='return Err(format!("footer amount timed out at PHP line '.$call->getStartLine().
                    ': expected {}, observed {:?}",expected,observed).into()); } } }';
                continue;
            }
            if ($poll=$call->getAttribute('requireVisible')) {
                $out[]='if !'.$this->visibleProbe($poll,$input).' { return Err("option not visible after '.$poll[1].' ms".into()); }';
                continue;
            }
            if ($guard=$call->getAttribute('guardStart')) {
                if ($guard instanceof E\MethodCall) $guard=$this->visibleProbe($guard->getAttribute('optionalVisibility'),$input);
                $guardChecks[]=$checks;
                $out[]='if '.$guard.' {';
                continue;
            }
            if ($guard=$call->getAttribute('throwIf')) {
                [$condition,$line]=$guard;
                if (isset($guard[2])) {
                    $this->usesOperations=true;
                    $out[]='if '.$condition.' { let detail=browser_script(&page,'.quoteRs($guard[2]).'.into()).await?; '.
                        'return Err(format!("browser wait failed at PHP line '.$line.': {:?}",detail).into()); }';
                } else $out[]='if '.$condition.' { return Err("browser wait failed at PHP line '.$line.'".into()); }';
                continue;
            }
            if ($loop=$call->getAttribute('softWait')) {
                [$condition,$timeout,$interval]=$loop;
                $out[]='{ let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.');';
                $out[]='while std::time::Instant::now()<deadline && '.$condition.' {';
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$interval.')).await; } }';
                continue;
            }
            if ($call->getAttribute('guardEnd') || $call->getAttribute('guardElse')) {
                $before=array_pop($guardChecks);
                $delta=$checks-$before;
                if ($delta) $out[]='_checks.set(_checks.get() + '.$delta.');';
                $embedded+=$delta;
                $checks=$before;
                if ($call->getAttribute('guardElse')) {
                    $guardChecks[]=$checks;
                    $out[]='} else {';
                } else $out[]='}';
                continue;
            }
            if ($retry=$call->getAttribute('menuRetry')) {
                [$kind,$data]=$retry;
                $out[]=match($kind) {
                    'begin'=>'{ let mut chosen=false; for _ in 0..'.$data.' {',
                    'already'=>'if '.$data.' { chosen=true; break; }',
                    'poll'=>'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$data[1].'); '.
                        'while std::time::Instant::now()<deadline { if '.$data[0].' { chosen=true; break; } '.
                        'tokio::time::sleep(std::time::Duration::from_millis('.$data[2].')).await; } if chosen { break; }',
                    'visible'=>'if '.$this->visibleProbe($data,$input).' {',
                    'probe','directProbe'=>'if '.$this->scriptProbe($data,$input).' { chosen=true; break; }'.
                        ($kind==='probe' ? ' }' : ''),
                    'chosen'=>'chosen=true; break; }',
                    'end'=>'} if !chosen { return Err("select option retry limit reached".into()); } }',
                };
                continue;
            }
            if ($loop=$call->getAttribute('dismissLoop')) {
                [$condition,$timeout,$interval,$capture]=$loop;
                $out[]='if '.$condition.' {';
                $out[]='let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.');';
                $out[]='while std::time::Instant::now()<deadline && '.$condition.' {';
                $out[]=$this->operation($call,'tab',$input);
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$interval.')).await; }';
                $out[]='if '.$condition.' { '.$this->screenshot($capture).' return Err("overlay still visible after '.$timeout.' ms".into()); } }';
                continue;
            }
            if ($loop=$call->getAttribute('zeroLoop')) {
                $out[]='let _ = '.$this->scriptProbe($loop,$input,true).';';
                continue;
            }
            if ($loop=$call->getAttribute('scriptLoop')) {
                $probe=$this->scriptProbe($loop,$input);
                $reason=$call->getAttribute('scriptFailure');
                $detail=$reason===null ? 'Null' : 'browser_script(&page,'.quoteRs($reason).'.into()).await?';
                $capture=$call->getAttribute('timeoutCapture');
                $out[]='if !'.$probe.' { '.($capture ? $this->screenshot($capture) : '').' return Err(format!("browser script timed out after '.$loop[1].' ms: {:?}", '.$detail.').into()); }';
                continue;
            }
            if ($call->hasAttribute('servicedProbe')) {
                $out[]=$this->pageRead($call,$input).';';
                continue;
            }
            if ($snapshot=$call->getAttribute('captureScript')) {
                $out[]='let '.$snapshot[0].' = '.$this->pageRead($snapshot[1],$input).';';
                continue;
            }
            if ($loop=$call->getAttribute('changeWait')) {
                [$read,$previous,$timeout,$delay]=$loop;
                $out[]='{ let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.');';
                $out[]='while std::time::Instant::now()<deadline {';
                $out[]='if '.$this->pageRead($read,$input).' != '.$previous.' { break; }';
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; } }';
                continue;
            }
            if ($snapshot=$call->getAttribute('enumComparison')) {
                $out[]='let '.$snapshot[0].' = ('.$input($snapshot[1]).').truthy();';
                continue;
            }
            if ($snapshot=$call->getAttribute('countSnapshot')) {
                $out[]='let '.$snapshot[0].' = '.$snapshot[1].';';
                continue;
            }
            if ($bindings=$call->getAttribute('bindStrings')) {
                $this->bindArguments($bindings,$input,$out);
                continue;
            }
            if ($call->hasAttribute('locatorChain')) {
                $setup='';
                $handle=$this->stepTarget($call,$input,$setup);
                $out[]=$setup.$this->operation($call,$handle,$input);
                continue;
            }
            if ($guard = $call->getAttribute('guardedWait')) {
                [$condition,$timeout,$interval,$immediate] = $guard;
                $deadline = 'assert!(std::time::Instant::now() < deadline, "browser wait timed out after '.$timeout.' ms at PHP line '.$call->getStartLine().'");';
                if ($call->hasAttribute('failureScript')) {
                    $this->usesOperations=true;
                    $script=quoteRs($call->getAttribute('failureScript'));
                    $deadline='if std::time::Instant::now() >= deadline { let detail=browser_script(&page,'.$script.
                        '.into()).await?; return Err(format!("browser wait timed out after '.$timeout.' ms at PHP line '.
                        $call->getStartLine().': {:?}",detail).into()); }';
                }
                if ($diagnosis=$call->getAttribute('screenDiagnosis')) {
                    $deadline='if std::time::Instant::now() >= deadline { let detail='.$diagnosis[1].
                        '; return Err(format!("{}{}", '.quoteRs($diagnosis[0]).', detail).into()); }';
                }
                if ($capture=$call->getAttribute('timeoutCapture')) {
                    $deadline='if std::time::Instant::now() >= deadline { '.$this->screenshot($capture).
                        ' return Err("browser wait timed out after '.$timeout.' ms".into()); }';
                }
                $out[]='{';
                $out[]='    let deadline = std::time::Instant::now() + std::time::Duration::from_millis('.$timeout.');';
                $out[]='    loop {';
                if (!$immediate) $out[]='        '.$deadline;
                if ($failure=$call->getAttribute('failureGuard')) {
                    [$failed,$message,$selector]=$failure;
                    $out[]='        if '.$failed.' { return Err(format!("{}{}", '.quoteRs($message).
                        ', page.text('.quoteRs($selector).').await).into()); }';
                }
                if (is_array($condition)) {
                    [$read,$wanted,$contains]=$condition;
                    $out[]='        let observed=browser_string('.$this->pageRead($read,$input).')?;';
                    if (is_string($contains)) {
                        $out[]='        let expected='.$input($wanted).';';
                        $out[]='        if !observed.is_empty() {';
                        $matches=$input(new E\Variable('@comparison',['amountComparison'=>$contains]));
                        $out[]='            if '.$matches.'.truthy() { break; }';
                        $out[]='        }';
                        $condition=null;
                    } else {
                        $out[]='        let expected=browser_string('.$input($wanted).')?;';
                        $condition=$contains ? 'observed.contains(expected.as_str())' :
                            (($condition[3] ?? false) ? 'observed!=expected' : 'observed==expected');
                    }
                }
                if ($condition!==null) $out[]='        if '.$condition.' { break; }';
                $out[]='        tokio::time::sleep(std::time::Duration::from_millis('.$interval.')).await;';
                if ($immediate) $out[]='        '.$deadline;
                $out[]='    }';
                $out[]='}';
                continue;
            }
            if ($call->hasAttribute('frontendPath')) {
                must(!$call->hasAttribute('platformPath') || $this->platform,$call,'expected platform role');
                $path=$call->getAttribute('frontendPath');
                if (is_string($path)) $this->recordRoute($path);
                if (is_string($path)) $out[]='browser.goto_frontend(&page, '.quoteRs($path).').await;';
                else {
                    $this->usesOperations=true;
                    $out[]='browser.goto_frontend(&page, &browser_string('.$input($path).')?).await;';
                }
                continue;
            }
            if (in_array($method,self::ACTIONS,true)) {
                if (in_array($method,['script','evaluate'],true)) {
                    must($objectHandle || ($call===end($chain) && $dest===null),$call,'script result is not a page');
                }
                $out[]=$this->operation($call,'tab',$input);
                $checks+=(int)str_starts_with($method,'assert');
                continue;
            }
            if ($method==='navigate') {
                [$url]=argsOf($call,1);
                $url=$this->argument($url);
                $path=frontendVisit($url,$this->pages,$this->platform);
                $this->recordRoute($path);
                $out[]=$path===null ? 'page.visit('.quoteRs(pathOf($url,$hook)).').await;'
                    : 'browser.goto_frontend(&page, '.quoteRs($path).').await;';
                continue;
            }
            if ($method==='wait') {
                [$seconds]=argsOf($call,1);
                must(($seconds instanceof S\Int_ || $seconds instanceof S\Float_) &&
                    is_finite($seconds->value) && $seconds->value>=0 && $seconds->value<=3600,
                    $call,'expected bounded literal browser wait');
                $millis=(int)round($seconds->value*1000);
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$millis.')).await;';
                continue;
            }
            if (in_array($method,['assertVisible','assertMissing','assertEnabled','assertDisabled'],true)) {
                [$selector]=argsOf($call,1);
                $selector=$this->argument($selector);
                if ($selector instanceof S\String_) {
                    must(explicitBrowserSelector($selector->value),$call,'expected explicit state selector');
                    $target=quoteRs($selector->value);
                } else {
                    $this->usesOperations=true;
                    $out[]='let _selector = browser_string('.$input($selector).')?;';
                    $out[]='if !browser_explicit(&_selector) { return Err("expected explicit state selector".into()); }';
                    $target='&_selector';
                }
                if ($poll=$call->getAttribute('visibilityPoll')) {
                    if ($method==='assertMissing') {
                        $out[]='browser.wait_until_gone(&page, '.$target.', '.$poll[0].', '.$poll[1].').await;';
                        continue;
                    }
                    $out[]='browser.poll_visibility(&page, '.$target.', '.$poll[0].', '.$poll[1].').await;';
                }
                $check=in_array($method,['assertVisible','assertMissing'],true) ? 'assert_visibility' : 'assert_enabled';
                $positive=in_array($method,['assertVisible','assertEnabled'],true) ? 'true' : 'false';
                $out[]='browser.'.$check.'(&page, '.$target.', '.$positive.').await;';
                ++$checks;
                continue;
            }
            $mapping=['press'=>'press','click'=>'click','fill'=>'fill','assertSee'=>'assert_see','assertDontSee'=>'assert_dont_see','assertPathIs'=>'assert_path','assertUrlIs'=>'url'];
            must(isset($mapping[$method]),$call,"unsupported method ".$method);
            if ($method==='press' && count($call->args)===2) {
                // Webpage::press(string $button) forwards to click(). PHP
                // accepts excess positional arguments. Only a literal is
                // safe to discard, since an expression may have side effects.
                [$button,$extra]=argsOf($call,2);
                must($extra instanceof S\String_,$extra,'unexpected press argument');
                $args=[$this->argument($button)];
                $method='click';
            } else {
                $args=array_map($this->argument(...),argsOf($call,$method==='fill'?2:1));
                if ($method==='press' && $args[0] instanceof S\String_ && explicitBrowserSelector($args[0]->value)) {
                    $method='click';
                }
            }
            if(str_starts_with($method,'assert'))$checks++;
            if ($method==='assertPathIs' && $args[0] instanceof S\String_ && str_contains($args[0]->value,'*')) {
                $out[]=$this->awaitPattern('location.pathname',lit($args[0]));
                continue;
            }
            if($method==='assertUrlIs'){
                must(!$frontend,$call,'frontend URL needs an explicit origin');
                $out[]='assert_eq!(page.url(), format!("{}{}", browser.url(), '.quoteRs(pathOf($args[0],$hook)).'));';continue;
            }
            if (in_array($method,['click','fill','press'],true) && !$args[0] instanceof S\String_) {
                $this->usesOperations=true;
                $out[]='let _selector = browser_string('.$input($args[0]).')?;';
                if ($method==='click') {
                    $out[]='let _selector = browser_click_selector(_selector)?;';
                }
                $second=$method==='fill' ? ', &browser_string('.$input($args[1]).')?' : '';
                $out[]='page.'.$method.'(&_selector'.$second.').await;';
                continue;
            }
            if ($method==='assertSee' || $method==='assertDontSee') {
                // Pest searches every visible text match, case-insensitively.
                // A body substring check also sees hidden nodes and does not
                // preserve the rendered text semantics of getByText().
                $needle=$args[0] instanceof S\String_ ? quoteRs($args[0]->value).'.to_owned()'
                    : 'String::from_utf8('.$input($args[0]).'.concat_bytes()?)?';
                $negative=$method==='assertDontSee' ? '.not()' : '';
                $out[]='let _needle = '.$needle.';';
                $out[]=$this->driver('laravel_browser::playwright_rs::expect(tab.get_by_text(&_needle, false).visible().first())'.
                    $negative.'.to_be_visible().await').';';
                continue;
            }
            if ($method==='fill' && !$args[1] instanceof S\String_) {
                $arg=$input($args[1]);
                $out[]='let Text(_input) = '.$arg.' else { return Err("expected browser string".into()); };';
                $out[]='page.fill('.quoteRs(lit($args[0])).', std::str::from_utf8(&_input)?).await;';
                continue;
            }
            $values=array_map('lit',$args);
            if($method==='click' && !explicitBrowserSelector($values[0])){
                must(preg_match('/^[a-zA-Z0-9 ]+$/D',$values[0]),$call,"ambiguous click selector");
                $values[0]='text='.$values[0];
            }
            $out[]='page.'.$mapping[$method].'('.implode(', ',array_map('quoteRs',$values)).').await;';
        }
        // A debug build can exhaust the test thread stack when all expanded
        // Page Object actions share one poll frame. Each chain owns its
        // temporaries and borrows the same page and assertion counter.
        if ($objectHandle && count($out)>1) {
            $out=['Box::pin(async {',...$out,'Result::Ok(()) }).await?;'];
        }
        return [[...$properties,...$out],$checks,'embedded'=>$embedded];
    }

    public function render(string $title, string $label, string $index, int $line,
        array $lines, int $checks, int $calls, bool $disk): array
    {
        if (array_filter($this->fakes) && $this->frontend===null) throw new DomainException('browser fake without a visit');
        if ($calls && $calls===count($this->setup)) {
            $lines = array_diff($lines,$this->setup);
            $calls = 0;
            $disk = false;
        }
        [$number,$row] = array_pad(explode('_',$index,2),2,null);
        $id = 'pest_'.($number+1).'_'.
            trim(substr(preg_replace('/[^a-z0-9]+/','_',strtolower($title)),0,64),'_');
        if ($row!==null) $id .= '_row_'.($row+1);
        if ($calls) array_unshift($lines,'let mut app = services(&browser)?;');
        if ($disk) array_unshift($lines,'let _disk_guard = FAKE_DISK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);');
        $lines[] = $calls ? 'app.finish()' : 'Ok(())';
        $code = "pub(super) async fn $id(browser: TestApp) -> Result<()> {\n    let _ = &browser;\n    ".implode("\n    ",$lines)."\n}";
        return [['line'=>$line,'source'=>$title,'pest_name'=>$label,'rust'=>$id,'assertions'=>$checks,
            'status'=>'generated','calls'=>$calls]+($this->platform ? ['platform_host'=>true] : [])+($this->routes ? ['frontend_routes'=>array_keys($this->routes)] : [])+
            (array_filter($this->fakes) ? ['backend'=>'php'] : []),$code];
    }

    public function suite(string $body, string $bindings, string $strict, array &$cases): string
    {
        if ($body==='') return '';
        $module = 'pest_cases_'.substr(hash('sha256',$body),0,12);
        $wrappers = [];
        $services = false;
        foreach ($cases as &$row) {
            if ($row['status']!=='generated') continue;
            $id = $row['rust'];
            $attribute = '#[laravel_test]';
            if ($row['calls'] || isset($row['backend'])) {
                $services = $services || $row['calls'];
                $attribute = '#[laravel_test(only = "php")]';
                $row['backend'] = 'php';
            }
            unset($row['calls']);
            $wrappers[] = "$attribute\nasync fn $id(app: TestApp) {\n    {$module}::$id(app).await.expect(\"Pest case\");\n}";
        }
        $runtime = file_get_contents(__DIR__.'/unit/runtime.rs');
        $runtime .= file_get_contents(__DIR__.'/browser-runtime.rs');
        if ($this->usesOperations || str_contains($body,'browser_script(&page,')) {
            $runtime .= file_get_contents(__DIR__.'/browser-ops.rs');
        }
        if ($services) {
            $runtime .= "\nfn services(browser: &TestApp) -> Result<Application> {\n".
                '    let dir = CaseDirectory::create()?;'."\n";
            foreach (['bindings.php'=>$bindings,'strict.php'=>$strict,'adapter.php'=>file_get_contents(__DIR__.'/unit/adapter.php')] as $name=>$content) {
                $runtime .= '    std::fs::write(dir.0.join("'.$name.'"), '.quoteRs($content).")?;\n";
            }
            $runtime .= '    Application::browser(dir, browser.fixture_directory()?)'."\n}\n";
        }
        return implode("\n",$wrappers)."\nmod $module {\n#![forbid(unsafe_code)]\n#![allow(dead_code)]\n\n".$runtime."\n#[allow(unused_imports)]\nuse super::*;\n".$body."\n}";
    }
}

// A fresh AST per variant prevents one row's browser bindings leaking to another.
final class BrowserScope extends PhpParser\NodeVisitorAbstract
{
    public function __construct(private array $properties) {}

    public function enterNode(PhpParser\Node $node)
    {
        if ($node instanceof E\PropertyFetch && $node->var instanceof E\Variable &&
            $node->var->name==='this' && $node->name instanceof Identifier && isset($this->properties[(string)$node->name])) {
            return new E\Variable('@property:'.$node->name,$node->getAttributes());
        }
        return null;
    }
}
