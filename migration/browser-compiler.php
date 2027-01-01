<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T, Identifier, Name};

require_once __DIR__.'/browser-ops.php';
require_once __DIR__.'/browser-context.php';
require_once __DIR__.'/browser-direct.php';
require_once __DIR__.'/browser-portable.php';
require_once __DIR__.'/browser-visits.php';

final class BrowserCompiler
{
    // The mark of a callback that PHP calls only during the step that takes it.
    public const NOW='/* called at once */ ';
    use BrowserOperations, BrowserContextPair, BrowserDirectEngine, BrowserPortable, BrowserLateVisits;
    public bool $known = false;
    private bool $frameScope=false;
    private bool $snapshots=false;
    private int $dialogIndex=0;
    private int $readIndex=0;
    private string $repeat;
    private string $checker;
    private array $objects;
    private ?string $page=null;
    private bool $canCheck;
    private array $fakes;
    private array $setup;
    private ?bool $frontend;
    private array $routes=[];
    private bool $roles;
    private bool $platform=false;
    public bool $runtimeSkip=false;
    public bool $pollsFixture=false;
    private bool $cleanup;
    private array $literals;
    // LARAVEL_TEST_BROWSER_SERVER=case: the PHP process of the case serves the application, with
    // its fakes and its open transaction, so nothing of the test has to cross to another process.
    public readonly bool $served;
    public int $blocks=0; // branches and loops around what is being written
    public int $visits=0; // pages that the test has opened
    public ?string $pageKind=null; // whether the variable of the page is what visit() gives or what a step gives

    private static function pathCheck(string $path): string
    {
        return BrowserWait::$timeout===5000 ? 'page.assert_path('.$path.').await;' : 'laravel_testing::assert_path_within_limit(&page, '.$path.').await;';
    }

    public function serve(string $url): string
    {
        $this->usesOperations=true;
        return 'browser.serve_from(&browser_string('.$url.')?);';
    }

    public function bind(string $name, E $value): void
    {
        $this->literals[$name] = $value;
    }

    // A literal dataset row may deliberately omit an optional action.
    // Only specialize direct calls on existing handles. The shared compiler
    // remains responsible for variable joins and non-browser branches.
    public function omitNullAction(T\If_ $stmt, array $variables): bool
    {
        $test=$stmt->cond;
        if ($stmt->else || $stmt->elseifs || count($stmt->stmts)!==1 ||
            !$test instanceof E\BinaryOp\NotIdentical || !$test->left instanceof E\Variable ||
            !is_string($test->left->name) || !$test->right instanceof E\ConstFetch ||
            strtolower((string)$test->right->name)!=='null') return false;
        $name=$test->left->name;
        $literal=$this->literals[$name] ?? null;
        $action=$stmt->stmts[0];
        return $literal instanceof E\ConstFetch && strtolower((string)$literal->name)==='null' &&
            str_starts_with($variables[$name] ?? '', '_dataset_') &&
            $action instanceof T\Expression && $action->expr instanceof E\MethodCall &&
            $action->expr->var instanceof E\Variable && is_string($action->expr->var->name) &&
            isset($this->objects[$action->expr->var->name]);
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
        $call->setAttribute('pageAction',$action);
        $call->args=[];
        $bindings=[];
        foreach ($step->args as $arg) {
            must($arg instanceof PhpParser\Node\Arg,$step,'unsupported page argument');
            $copy=clone $arg;
            $copy->value=$this->argument($arg->value);
            $expr=$copy->value;
            if ($expr instanceof E\Variable || called($expr,['base64_encode']) ||
                $expr instanceof E\Ternary || $expr instanceof E\BinaryOp\Mul ||
                ($expr instanceof E\ConstFetch && !in_array(strtolower((string)$expr->name),['true','false','null'],true)) ||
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

    public function __construct(private ?BrowserPages $pages, public readonly bool $preserveInactive=false,
        private ?string $filename=null)
    {
        $this->served=getenv('LARAVEL_TEST_BROWSER_SERVER')==='case';
    }

    public function lifecycle(array $tree): array
    {
        [$before,$after,$this->repeat,$this->checker] = file(__DIR__.'/known.txt',FILE_IGNORE_NEW_LINES);
        foreach ($tree as $i=>$stmt) {
            if ($stmt instanceof T\Expression && fingerprint($stmt->expr)===$before &&
                ($tree[$i+1] ?? null) instanceof T\Expression && fingerprint($tree[$i+1]->expr)===$after) {
                $this->known = true;
                array_splice($tree,$i,2);
                break;
            }
        }
        return $this->contextPair($tree);
    }

    public function requiresPair(): bool
    {
        return $this->contextPair;
    }

    public function repetition(E\MethodCall $node): void
    {
        [$times] = argsOf($node,1);
        must(($times instanceof S\Int_ && $times->value===1) ||
            ($this->known && fingerprint($times)===$this->repeat && (getenv('BENCH_COPIES')?:'1')==='1'),
            $node,'dataset or repetition');
    }

    // A runtime value can fill an entire route segment. Keep the origin
    // and every separator literal, and never advertise a guessed warmup URL.
    private function runtimeVisit(E $url, callable $input): ?array
    {
        $frontend=!projectFrontend() && browserContextCall($url) && (string)$url->name==='frontendUrl' && $url->args;
        $path=$frontend ? argsOf($url,1)[0] : $url;
        if ($frontend && ($path instanceof E\Variable && is_string($path->name) || $this->served && $path instanceof E\BinaryOp\Concat)) {
            $this->usesOperations=true;
            return [true,'&browser_frontend_path('.$input($path).')?'];
        }
        if (!$path instanceof S\InterpolatedString) return null;
        $parts=$path->parts;
        must(count($parts)>=2 && count($parts)<=3 && $parts[0] instanceof PhpParser\Node\InterpolatedStringPart &&
            preg_match('~^/(?:[A-Za-z0-9_-]+/)*$~D',$parts[0]->value) &&
            (!isset($parts[2]) || ($parts[2] instanceof PhpParser\Node\InterpolatedStringPart &&
                preg_match('~^(?:/[A-Za-z0-9_-]+)+/?$~D',$parts[2]->value))),
            $path,'expected a complete route segment');
        $field=$parts[1];
        must(($field instanceof E\Variable && is_string($field->name)) ||
            ($field instanceof E\PropertyFetch && $field->var instanceof E\Variable &&
                is_string($field->var->name) && $field->name instanceof Identifier),
            $path,'expected a route variable or model field');
        $this->usesOperations=true;
        return [$frontend,'&format!("{}{}{}", '.quoteRs($parts[0]->value).', browser_route_segment('.
            $input($field).')?, '.quoteRs($parts[2]->value ?? '').')'];
    }

    // The hosts that the project declares as its own, besides that of the case's server.
    private function hosts(): array
    {
        return $this->served ? self::declaredHosts() : [];
    }

    public static function declaredHosts(): array
    {
        $hosts=projectNames('hosts');
        foreach ($hosts as $host) {
            if (!is_string($host) || !preg_match('/^(?:\*|[a-z0-9_-]+)(?:\.(?:\*|[a-z0-9_-]+))*(?::(?:\*|\d{1,5}))?$/Di',$host) || preg_match('/^[*.]+(?::|$)/D',$host))
                throw new RuntimeException('Expected hosts such as shop.localhost, *.shop.localhost or *.shop.localhost:3000 in the project names');
        }
        return array_values($hosts);
    }

    // A URL that PHP computes: route('login'), url('/'), a variable. The path of an application's URL
    // is the same whatever origin its process gives it. An origin of another site fails in PHP.
    // $ofHost: the caller puts another host before the path.
    private function computedVisit(E $url, callable $input, bool $ofHost = false): ?string
    {
        if (($url instanceof S\String_ && !($this->hosts() && preg_match('~^https?://~i',$url->value))) || (browserContextCall($url) && (!$this->served || browserFrontendCall($url))) || browserFrontendPath($url) || baseUrl($url) ||
            ($url instanceof E\BinaryOp\Concat && baseUrl($url->left))) return null;
        $this->usesOperations=true;
        return '&browser_string('.$input(new E\Variable('@path',['applicationPath'=>$url,'ofHost'=>$ofHost])).')?';
    }

    private function recordRoute(?string $path): void
    {
        if ($path!==null && preg_match('~^/(?!api(?:/|$))[a-zA-Z0-9_-]+(?:/[a-zA-Z0-9_-]+)*$~D',$path)) {
            $this->routes[$path]=true;
        }
    }

    public function begin(array $hooks, E\Closure $body, array $cleanup): array
    {
        $this->page = $this->pageKind = null;
        $this->visits = $this->blocks = $this->left = 0;
        $this->objects = [];
        $this->setup = [];
        $this->routes = [];
        $this->fakes = ['notification'=>false,'mail'=>false,'queue'=>false,'http'=>false,'storage'=>[],'bus'=>[]];
        $this->roles = false;
        $this->platform=false;
        $this->runtimeSkip=false;
        $this->snapshots=false;
        $this->pollsFixture=false;
        $this->frontend = null;
        $this->asksForPlaywright = $this->pairAsks || self::commentAsks($body);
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

    public function page(): ?string
    {
        return $this->page;
    }

    // The name that the page has from here on.
    public function namePage(?string $name, ?string $kind): void
    {
        $this->page=$name;
        $this->pageKind=$kind;
    }

    public function sharedPage(): bool
    {
        return str_starts_with($this->page ?? '', '@property:');
    }

    /** The pages that the test left to visit another one: their number, handles, objects and kind. */
    private array $others = [];
    private int $left = 0;

    // Goes on with the page that a statement of the test takes, when it is one that the test left.
    public function focus(PhpParser\Node $stmt): array
    {
        if (!$this->others || $this->blocks) return [];
        $names=[];
        foreach ((new PhpParser\NodeFinder())->findInstanceOf([$stmt],E\Variable::class) as $one) if (is_string($one->name)) $names[$one->name]=true;
        $taken=array_intersect_key($this->others,$names);
        if (count($taken)!==1 || isset($names[$this->page ?? ''])) return [];
        $name=(string)array_key_first($taken);
        [$number,$handles,$objects,$kind]=$taken[$name];
        unset($this->others[$name]);
        $lines=[...$this->leave(),"let (page, _pest_desktop) = _page_$number.clone();"];
        [$this->page,$this->handles,$this->objects,$this->pageKind]=[$name,$handles,$objects,$kind];
        return $lines;
    }

    // Each visit() of a case with its own application has a browser context of its own, so the first page goes on.
    private function leave(): array
    {
        if (!$this->served || $this->blocks || !preg_match('/^[a-z_]/i',$this->page ?? '')) return [];
        $number=++$this->left;
        $this->others[$this->page]=[$number,$this->handles,$this->objects,$this->pageKind];
        return ["let _page_$number = (page.clone(), _pest_desktop.clone());"];
    }

    public function scope(bool $cleanup = false): void
    {
        $this->others = [];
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
        $saved=[$this->page,$this->objects,$this->handles,$this->literals,$this->canCheck,$this->pageKind,$this->others];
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
        [$this->page,$this->objects,$this->handles,$this->literals,$this->canCheck,$this->pageKind,$this->others]=$saved;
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

    // A Page Object is a browser handle, not a PHP service argument. For a
    // read followed by a nullable substring guard, evaluate the read once
    // inside each iteration and return that exact observation on success.
    public function capturedTextProbe(E\Closure $probe): ?array
    {
        if (count($probe->uses)!==1 || count($probe->stmts)!==2) return null;
        $capture=$probe->uses[0];
        $name=$capture->var->name;
        if (!is_string($name) || !isset($this->objects[$name])) return null;
        [$first,$last]=$probe->stmts;
        $set=$first->expr ?? null;
        $ternary=$last->expr ?? null;
        $type=$probe->returnType;
        must(!$capture->byRef && (!$type || ($type instanceof PhpParser\Node\NullableType &&
            $type->type instanceof Identifier && (string)$type->type==='string')) &&
            $first instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !in_array($set->var->name,[$name,'this'],true) &&
            $set->expr instanceof E\MethodCall && $set->expr->var instanceof E\Variable &&
            $set->expr->var->name===$name && !$set->expr->args &&
            $last instanceof T\Return_ && $ternary instanceof E\Ternary &&
            called($ternary->cond,['str_contains']) && $ternary->if instanceof E\Variable &&
            $ternary->if->name===$set->var->name && $ternary->else instanceof E\ConstFetch &&
            strtolower((string)$ternary->else->name)==='null',$probe,'expected nullable page text probe');
        [$haystack,$needle]=argsOf($ternary->cond,2);
        must($haystack instanceof E\Variable && $haystack->name===$set->var->name &&
            $needle instanceof S\String_,$probe,'expected captured text and literal substring');
        return [$set->expr,$needle];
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
        $probe='browser.optional_visibility(&page, '.$query.', '.$timeout.', '.$delay.')'.
            '.await.expect("checking optional visibility")';
        return $setup ? '{ '.$setup.$probe.' }' : $probe;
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
        if ($landing=$read->getAttribute('landingRead')) {
            [$steps,$suffix,$timeout,$delay]=$landing;
            $out=[];
            $this->emitSteps($steps,$out,$value,true);
            $inner=clone $read;
            $inner->setAttribute('landingRead',null);
            $url=$this->pageRead($inner,$value);
            return '{ '.implode(' ',$out).' let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); '.
                'loop { let observed=browser_string('.$url.')?; if !observed.ends_with('.quoteRs($suffix).') { break text(&observed); } '.
                'tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; '.
                'if std::time::Instant::now() >= deadline { break '.$url.'; } } }';
        }
        if ($number=$read->getAttribute('firstNumber')) {
            $this->usesOperations=true;
            return 'Int('.$number.')';
        }
        if ($fields=$read->getAttribute('fieldReads')) {
            $entries=[];
            foreach ($fields as $key=>$field) {
                $entries[]='(text('.quoteRs($key).'), '.$this->pageRead($field,$value).')';
            }
            return 'Array(vec!['.implode(', ',$entries).'])';
        }
        if ($poll=$read->getAttribute('containsSnapshot')) {
            [$needle,$timeout,$delay]=$poll;
            $inner=clone $read;
            $inner->setAttribute('containsSnapshot',null);
            $label='browser_string('.$this->pageRead($inner,$value).')?';
            return '{ let needle=browser_string('.$value($needle).')?; '.
                'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); '.
                'loop { let unconfirmed=std::cell::Cell::new(false); let observed='.$label.'; '.
                'if !unconfirmed.get() && observed.contains(&needle) { break text(&observed); } '.
                'tokio::time::sleep(std::time::Duration::from_millis('.$delay.').min(deadline.saturating_duration_since(std::time::Instant::now()))).await; '.
                'if std::time::Instant::now() >= deadline { let detail=if unconfirmed.get() { "unconfirmed".to_owned() } else { observed }; '.
                'return Err(format!("expected {} after '.$timeout.' ms, read {}", needle, detail).into()); } } }';
        }
        if ($read->getAttribute('normalizedSpaces')) {
            $inner=clone $read;
            $inner->setAttribute('normalizedSpaces',null);
            return 'text(&browser_string('.$this->pageRead($inner,$value).')?.replace([\'\u{a0}\', \'\u{202f}\'], " "))';
        }
        if ($test=$read->getAttribute('visibleText')) {
            $inner=clone $read;
            $inner->setAttribute('visibleText',null);
            return 'if '.$test.' { '.$this->pageRead($inner,$value).' } else { text("") }';
        }
        if ($probe=$read->getAttribute('snapshotProbe')) {
            [$source,$timeout,$delay,$capture]=$probe;
            $accept=$capture ? 'if matches!(&observed, Array(_)) { break observed; } ' :
                'let observed=Text(observed.concat_bytes()?); if observed != text("") { break observed; } ';
            $this->usesOperations=true;
            return '{ let source=browser_string('.$value($source).')?; '.
                'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); loop { '.
                'let observed=browser_script(&page, source.clone()).await?; '.$accept.
                'tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; '.
                'if std::time::Instant::now()>=deadline { '.($capture ? $this->screenshot($capture) : '').
                ' return Err("snapshot timed out at PHP line '.$read->getStartLine().'".into()); } } }';
        }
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
        if ($menu=$read->getAttribute('menuRead')) {
            [[$direct,$unavailable],$steps,$item]=$menu;
            $out=[];
            $this->emitSteps($steps,$out,$value,true);
            return 'Bool('.$direct.' || (!('.$unavailable.') && { '.implode(' ',$out).' '.$item.' }))';
        }
        if ($poll=$read->getAttribute('optionalVisibility')) {
            $out=[];
            if ($steps=$read->getAttribute('beforeProbe')) {
                [,$checks]=$this->emitSteps($steps,$out,$value,true);
                if ($checks) $out[]='_checks.set(_checks.get() + '.$checks.');';
            }
            $probe=$this->visibleProbe($poll,$value);
            $result=$read->getAttribute('negateProbe') ? '!visible' : 'visible';
            $after=[];
            if ($steps=$read->getAttribute('afterProbe')) {
                [,$checks]=$this->emitSteps($steps,$after,$value,true);
                if ($checks) $after[]='_checks.set(_checks.get() + '.$checks.');';
            }
            return '{ '.implode(' ',$out).' let visible='.$probe.'; '.implode(' ',$after).' Bool('.$result.') }';
        }
        must(in_array((string)$read->name,self::READS,true),$read,'unsupported page read');
        $setup='';
        $target=$this->stepTarget($read,$value,$setup);
        $expression=$this->readOperation($read,$target,$value);
        if ($setup!=='') $expression='{ '.$setup.$expression.' }';
        if ($steps=$read->getAttribute('beforeRead')) {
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
        if ($read->getAttribute('digitCount')) return 'Int(browser_digit_count('.$expression.')?)';
        if ($read->getAttribute('trimCells')) return 'browser_trim_cells('.$expression.', '.
            ($read->hasAttribute('nonemptyCells') ? 'true' : 'false').', '.
            ($read->getAttribute('lastLine') ? 'true' : 'false').')?';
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

    // Keep application reads opt-in. The role adapter of the project exposes what
    // its project names list, never a general-purpose frontend session value.
    private function roleObservation(E $x): ?string
    {
        if (!$this->roles || !$this->frontend) return null;
        if ($x instanceof E\BinaryOp\Coalesce && $x->right instanceof E\ConstFetch &&
            strtolower((string)$x->right->name)==='null') {
            $call=$x->left;
            [$session,$keys]=projectNames('session_kind')+[null,[]];
            if ($session===null) return null;
            foreach (array_reverse($keys) as $key) {
                if (!$call instanceof E\ArrayDimFetch || !$call->dim instanceof S\String_ ||
                    $call->dim->value!==$key) return null;
                $call=$call->var;
            }
            if (!browserContextCall($call) || (string)$call->name!==$session) return null;
            $observation='kind';
        } elseif (browserContextCall($x)) {
            $call=$x;
            $observation=projectNames('observations')[(string)$call->name] ?? null;
            if ($observation===null) return null;
        } else return null;
        must(getenv('LARAVEL_TEST_BROWSER_ROLES') && browserRoleSource()!==null,
            $call,'expected a configured role adapter');
        [$page]=argsOf($call,1);
        must($this->page!==null && $page instanceof E\Variable && $page->name===$this->page,
            $call,'expected current frontend page');
        $this->usesOperations=true;
        return 'browser_value(browser_roles::observe_entity(&browser, &page, '.quoteRs($observation).').await?)?';
    }

    public function value(E $x, callable $value, callable $invoke, array &$lines): ?string
    {
        if (($observation=$this->roleObservation($x))!==null) return $observation;
        if ($url=$x->getAttribute('applicationPath')) {
            $hosts=$this->hosts();
            if ($hosts && $this->portable) return 'browser_data::address('.$value($url).', &['.implode(', ',array_map(quoteRs(...),$hosts)).'])?';
            return $hosts ? $invoke('Project::address($args[0], '.var_export($hosts,true).')',[$value($url)]) :
                $invoke(($this->served && !$this->portable && !$x->getAttribute('ofHost') ? 'applicationAddress' : 'applicationPath').'($args[0])',[$value($url)]);
        }
        if ($preview=$x->getAttribute('changedPreview')) {
            [$count,$before]=$preview;
            $this->usesOperations=true;
            return '{ let Int(previous)='.$value($before).' else { return Err("expected integer preview".into()); }; '.
                'match '.$count.' { Some(current) if current!=0 && current!=previous => Int(current), _ => Null } }';
        }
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
        if ($x->hasAttribute('emptyMenuLabel')) {
            return 'if matches!(&menu_observed, Text(bytes) if bytes.is_empty()) { text('.
                quoteRs($x->getAttribute('emptyMenuLabel')).') } else { menu_observed.clone() }';
        }
        if ($id=$x->getAttribute('pageString')) return $id.'.clone()';
        $x=$this->unwrapLocator($this->withSelectors($x,$value,$lines));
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
                $destination=null;
                $actions=$this->pages->expand($object,array_map(fn($step)=>$this->pageArguments($step,true),$prefix),
                    true,destination:$destination);
                $object=$destination ?? $object;
                $out=[];
                [$setup,$checks]=$this->emitSteps($actions,$out,$value,true);
                array_push($lines,...$setup);
                if ($checks) $lines[]='_checks.set(_checks.get() + '.$checks.');';
            }
            $call=$this->pageArguments($x,false);
            $read=$this->pages->read($object,$call,numeric:true);
            $this->bindArguments($call->getAttribute('pageBindings',[]),$value,$lines);
            if ($condition=$read->getAttribute('conditionRead')) return 'Bool('.$condition.')';
            if ($blob=$read->getAttribute('blobRead')) {
                [$steps,$source,$timeout,$delay]=$blob;
                $out=[];
                $this->emitSteps($steps,$out,$value,true);
                $this->usesOperations=true;
                $encoded='{ '.implode(' ',$out).' let source=browser_string('.$value($source).')?; '.
                    'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.'); loop { '.
                    'if std::time::Instant::now() >= deadline { return Err("blob download timed out".into()); } '.
                    'if let Text(bytes)=browser_script(&page, source.clone()).await? { if !bytes.is_empty() { break Text(bytes); } } '.
                    'tokio::time::sleep(std::time::Duration::from_millis('.$delay.')).await; } }';
                return $invoke('decodeBrowserBlob($args[0])',[$encoded]);
            }
            $result=$this->pageRead($read,$value);
            if ($read->hasAttribute('strictTrue')) return 'Bool(matches!('.$result.', Bool(true)))';
            if ($read->hasAttribute('cellIndex')) return '('.$result.').get(&Int('.$read->getAttribute('cellIndex').'))?';
            if ($read->hasAttribute('ungroup')) {
                return 'text(&browser_string('.$result.')?.replace([\'.\', \' \', \'\\u{a0}\'], ""))';
            }
            if ($read->hasAttribute('measuredJson')) {
                $decode='json_decode($raw,true,512,JSON_THROW_ON_ERROR)';
                $nullable=$read->getAttribute('measuredJson');
                $body=$nullable ? '($raw === "" ? null : '.$decode.')' : $decode;
                return $invoke('(static fn(string $raw): '.($nullable ? '?' : '').'array => '.$body.')($args[0])',[$result]);
            }
            if ($counts=$read->getAttribute('namedCellCounts')) {
                [$width,$indices]=$counts;
                $fields=[];
                foreach ($indices as $key=>$index) $fields[]='(text('.quoteRs($key).'), Int('.$index.'))';
                return $invoke('browserCellCounts($args[0],$args[1],$args[2])',
                    [$result,'Int('.$width.')','Array(vec!['.implode(',',$fields).'])']);
            }
            if ($mode=$read->getAttribute('numericRead')) {
                return $invoke('browserNumber($args[0], $args[1])',[$result,'text('.quoteRs($mode).')']);
            }
            return $result;
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Identifier &&
            in_array((string)$x->name,[...self::READS,'screenshot'],true) && ($target=$this->handle($x->var))!==null &&
            ($target!=='tab' || (string)$x->name!=='screenshot')) {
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
        if ($this->served || !$x instanceof E\StaticCall || !$x->name instanceof Identifier || (string)$x->name!=='fake') return false;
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

    private function operationChecks(E\MethodCall $call, int &$embedded): int
    {
        $method=(string)$call->name;
        if ($method==='assertQueryStringHas') {
            // The plugin checks for the query, then its key, then an optional value.
            $expected=isset($call->args[1]) ? $this->argument($call->args[1]->value) : null;
            return !$expected || ($expected instanceof E\ConstFetch && strtolower((string)$expected->name)==='null') ? 2 : 3;
        }
        // Pest skips the negative substring check if the attribute is missing.
        if ($method==='assertAttributeDoesntContain') {
            ++$embedded;
            return 0;
        }
        // Each of these checks two conditions on a successful call.
        if (in_array($method,['assertNoSmoke','assertIndeterminate','assertAttributeContains'],true)) return 2;
        return (int)str_starts_with($method,'assert');
    }

    // Return null to delegate a Laravel/Pest statement to the shared compiler.
    public function action(E $x, callable $value, array $variables): ?array
    {
        if ($messages=$x->getAttribute('contextProbe')) return $this->contextProbe($messages);
        if ($x->hasAttribute('contextResult')) {
            return [['assert!(navigation.is_err(), "{}", '.quoteRs($x->getAttribute('contextResult')).');'],1];
        }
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
            must(!in_array($x->var->name,$canCheck ? ['this','check'] : ['this'],true) && $x->var->name!==$page && !isset($objects[$x->var->name]),$x,'reassigned page handle');
            $dest=$x->var->name;$x=$x->expr;
        }
        $input = function(E $arg) use ($value,&$out): string { return $value($arg,$out); };
        $x=$this->unwrapLocator($this->withSelectors($x,$input,$out));
        if ($dest===null && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
            in_array((string)$x->name,['keyDown','keyUp'],true) && $this->handle($x->var)==='tab' &&
            !($x->var instanceof E\Variable && $x->var->name===$page)) {
            [$key]=argsOf($x,1);
            return [[...$out,$this->keyboardStep($this->argument($key),(string)$x->name==='keyDown')],0];
        }
        if ($dest!==null && $this->readsVisit($x)) return null;
        if ($dest!==null && $x instanceof E\MethodCall && ($handle=$this->handle($x))!==null) {
            must(!isset($variables[$dest]),$x,'ambiguous locator assignment');
            $this->handles[$dest]=$handle;
            return [$out,0];
        }
        if ($dest!==null) unset($this->handles[$dest]);
        if ($dest===null && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
            ($target=$this->handle($x->var))!==null && $target!=='tab') {
            $out[]=$this->operation($x,$target,$input);
            $embedded=0;
            $count=$this->operationChecks($x,$embedded);
            return [$out,$count,'embedded'=>$embedded];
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
        if ($this->contextPair && browserContextCall($x) && (string)$x->name==='browsingAs' &&
            !$this->visited() && $dest===null && !$roles && getenv('LARAVEL_TEST_ROLE_MODELS')==='before' &&
            getenv('LARAVEL_TEST_BROWSER_ROLES') && projectNames('admin_fixtures')) {
            [$model]=argsOf($x,1);
            must(browserContextCall($model) && in_array((string)$model->name,projectNames('admin_fixtures'),true) && !$model->args,
                $x,'expected an isolated admin fixture');
            $roles=true;
            return [['mod browser_roles { include!(env!("LARAVEL_TEST_BROWSER_ROLES")); }'],0,
                'role'=>[null,['browserContextAdmin',null,null,[$model]]]];
        }
        if (browserContextCall($x) && (string)$x->name==='browsingAsGuest' && (!$this->served || browserRoleSource()!==null)) {
            argsOf($x,0);
            must(!$this->visited() && $dest===null && browserRoleSource()!==null,$x,'expected a fresh guest page');
            return null; // Run the fixture hook through the trusted PHP context.
        }
        // Without an adapter, the method of the project does it: its page is of Rust.
        if (browserContextCall($x) && (!$this->served || browserRoleSource()!==null) && (str_starts_with((string)$x->name,'browsingAs') ||
            browserSignIn((string)$x->name))) {
            must(($frontend || $this->served && $this->visits) && ($dest===null || ($dest!==$page && !isset($objects[$dest]))),$x,'expected frontend role assignment');
            $platform=in_array((string)$x->name,projectNames('platform_roles'),true);
            must(!$roles || $this->platform===$platform,$x,'mixed platform and customer roles');
            $this->platform=$platform;
            if (!$roles) {
                $out[]=getenv('LARAVEL_TEST_BROWSER_ROLES')
                    ? 'mod browser_roles { include!(env!("LARAVEL_TEST_BROWSER_ROLES")); }'
                    : 'mod browser_roles { include!(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/support/browser_roles.rs")); }';
                $roles = true;
            }
            $role=browserRole($x,$page);
            if (browserSignIn($role[0])) must($dest===null,$x,'sign-in returns the existing page');
            must($dest===null || !isset($variables[$dest]) || getenv('LARAVEL_TEST_ROLE_MODELS')==='before',
                $x,'reassigned role target');
            return [$out,0,'role'=>[$dest,$role]];
        }
        if ($dest===null && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
            $this->handle($x->var)==='tab' && !($x->var instanceof E\Variable && $x->var->name===$page)) {
            $out[]=$this->operation($x,'tab',$input);
            $embedded=0;
            $count=$this->operationChecks($x,$embedded);
            return [$out,$count,'embedded'=>$embedded];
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
            $last=end($chain);
            if ($dest!==null && $x instanceof E\Variable && $last instanceof E\MethodCall &&
                $last->name instanceof Identifier && $pages->returnsValue($objects[$x->name],$last,count($chain)>1) &&
                !$pages->dialogRead($objects[$x->name],$last)) return null;
            // The first constructor argument is evaluated before any other
            // property bindings. Use the same visit path as a named page so
            // the origin, active handles, fake plan and routes stay in sync.
            if ($x instanceof E\New_ && called($x->args[0]->value ?? null,['visit'])) {
                $args=argsOf($x,count($x->args));
                $handle=new E\Variable('@constructor:'.$this->readIndex++);
                [$out]=$this->action(new E\Assign($handle,$args[0]),$value,$variables);
                $x=clone $x;
                $x->args[0]=new PhpParser\Node\Arg($handle);
            }
            $object = $x instanceof E\New_ ? $this->constructPage($x,$input,$out) : $objects[$x->name];
            // Property values belong to the instance, beyond the async block
            // that contains just this chain of actions.
            $properties=$out;
            $out=[];
            $destination=null;
            $chain = $pages->expand($object,array_map(fn($step)=>$this->pageArguments($step,true),$chain),
                $dest!==null,destination:$destination);
            if ($dest!==null && !($chain && end($chain)->hasAttribute('dialogResult'))) {
                $objects[$dest]=$destination ?? $object;
            }
        }elseif(called($x,['visit'])){
            must(!$this->cleanup && !$this->sharedPage(),$x,'cannot replace shared browser page');
            $left=$dest!==null ? $this->leave() : [];
            $this->handles=$objects=[];
            [$url]=argsOf($x,1);
            $url=$this->argument($url);
            // withHost(): the case's own server, by another name of this machine.
            $host=null;
            if ($chain && $chain[0] instanceof E\MethodCall && (string)$chain[0]->name==='withHost') {
                must($this->served,$x,'unsupported method withHost');
                [$named]=argsOf(array_shift($chain),1);
                $this->usesOperations=true;
                $host='&browser_string('.$input($this->argument($named)).')?';
            }
            try {
                $dynamic=$this->runtimeVisit($url,$input);
            } catch (DomainException $error) {
                // Not a whole route segment, which PHP can still join.
                if (browserContextCall($url)) throw $error;
                $dynamic=null;
            }
            $path=null;
            if ($dynamic) {
                [$nextFrontend,$target]=$dynamic;
            } elseif (($path=$this->computedVisit($url,$input,$host!==null))!==null) {
                [$nextFrontend,$target]=[false,$path];
            } else {
                $path=frontendVisit($url,$this->pages);
                $this->recordRoute($path);
                $nextFrontend=$path!==null;
                $target=quoteRs($path ?? pathOf($url,$hook));
            }
            must($frontend===null || $frontend===$nextFrontend,$url,'mixed browser origins');
            if ($frontend===null && array_filter($this->fakes)) {
                $fakes = $this->fakes;
                $extended=$fakes['bus'] || $fakes['queue'];
                $method=$extended ? 'browser_fake_plan' : 'browser_fakes';
                $jobs=$extended ? ', &['.implode(', ',array_map('quoteRs',$fakes['bus'])).'], '.
                    ($fakes['queue'] ? 'true' : 'false') : '';
                $out[]='browser.'.$method.'('.($fakes['mail']?'true':'false').', '.($fakes['http']?'true':'false').
                    ', &['.implode(', ',array_map('quoteRs',$fakes['storage'])).']'.$jobs.');';
            }
            $frontend = $nextFrontend;
            // Each visit() of Pest has a browser context of its own: the second one is nobody's session.
            $isApart=$this->served && !$frontend && ($this->visits>0 || $this->blocks || $this->hosts() && $path!==null && str_starts_with($path,'&browser_string('));
            if ($host!==null) {
                must(!$frontend,$x,'a frontend with another host');
                $isApart=true;
                $target='&browser.address_on('.$host.', '.$target.')';
            }
            array_push($out,...$left);
            $out[]='let page = browser.'.($frontend?'visit_frontend':($isApart?'visit_at':'visit')).'('.$target.').await;';
            $out[]='let _pest_desktop = browser.pest_desktop(&page).await?;';
            $page=$dest;
            ++$this->visits;
            if ($dest===null && count($chain)===2 && $chain[0] instanceof E\MethodCall &&
                (string)$chain[0]->name==='page' && $chain[1] instanceof E\MethodCall &&
                (string)$chain[1]->name==='goto') {
                argsOf($chain[0],0);
                array_shift($chain);
            }
        }elseif ($page===null || !$x instanceof E\Variable || $x->name!==$page || $dest!==null) {
            return null;
        }else{
            must($chain,$x,'expected page action');
        }
        return $this->emitSteps($chain,$out,$input,$objectHandle,$dest,$properties);
    }

    private function keyboardStep(E $key, bool $down): string
    {
        must($key instanceof S\String_ && $key->value!=='',$key,'expected a literal keyboard key');
        return $this->driver('tab.keyboard().'.($down?'down':'up').'('.quoteRs($key->value).').await').';';
    }

    // Keep callback statements separate so script results cannot be chained
    // as pages. Validate the receiver before substituting Page Object bindings.
    public static function callbackActions(E $callback, string $method): array
    {
        must(($callback instanceof E\ArrowFunction || $callback instanceof E\Closure) &&
            count($callback->params)===1 && !$callback->byRef && !$callback->attrGroups &&
            (!$callback->returnType || ($callback instanceof E\Closure && pestVoid($callback))),
            $callback,'expected a browser callback with one page');
        $param=$callback->params[0];
        $type=$method==='withinFrame' ? 'Pest\Browser\Api\AwaitableWebpage' : 'Pest\Browser\Api\Webpage';
        must((!$param->type || ($param->type instanceof Name\FullyQualified &&
            (string)$param->type===$type)) &&
            !$param->byRef && !$param->variadic && !$param->default && !$param->attrGroups,
            $param,'expected a page parameter');
        $captures=[];
        foreach ($callback->uses ?? [] as $use) {
            must(!$use->byRef && $use->var->name!==$param->var->name,$use,'invalid browser capture');
            $captures[$use->var->name]=true;
        }
        $finder=new PhpParser\NodeFinder();
        $statements=$callback instanceof E\ArrowFunction ? [new T\Expression($callback->expr)] : $callback->stmts;
        $actions=[];
        foreach ($statements as $stmt) {
            must($stmt instanceof T\Expression && $stmt->expr instanceof E\MethodCall,$stmt,'expected callback page action');
            $node=$stmt->expr;
            $chain=[];
            while ($node instanceof E\MethodCall) {
                must($node->name instanceof Identifier,$node,'dynamic callback action');
                foreach ($finder->findInstanceOf($node->args,E\Variable::class) as $variable) {
                    must(is_string($variable->name) && $variable->name!==$param->var->name && $variable->name!=='this' &&
                        ($callback instanceof E\ArrowFunction || isset($captures[$variable->name])),
                        $variable,'unbound browser callback argument');
                }
                array_unshift($chain,$node);
                $node=$node->var;
            }
            must($node instanceof E\Variable && $node->name===$param->var->name,$node,'expected browser callback page');
            $actions[]=$chain;
        }
        return $actions;
    }

    // Pest implements these helpers in terms of other Webpage actions.
    // Reuse the same selector handling, assertion counting and wait bounds.
    private function pageSteps(array $chain): Generator
    {
        foreach ($chain as $call) {
            must($call instanceof E\MethodCall,$call,'unsupported page property');
            if ($call->hasAttribute('locatorChain')) { yield $call; continue; }
            if ((string)$call->name==='pressAndWaitFor') {
                $args=argsOf($call,count($call->args));
                must(count($args)===1 || count($args)===2,$call,'expected a button and optional wait');
                yield new E\MethodCall($call->var,'press',[new PhpParser\Node\Arg($args[0])],$call->getAttributes());
                $delay=$this->argument($args[1] ?? new S\Int_(1));
                yield new E\MethodCall($call->var,'wait',[new PhpParser\Node\Arg($delay)],$call->getAttributes());
            } elseif ((string)$call->name==='waitForText') {
                yield new E\MethodCall($call->var,'assertSee',$call->args,$call->getAttributes());
            } else yield $call;
        }
    }

    private function emitSteps(array $chain, array &$out, callable $input, bool $objectHandle,
        ?string $dest=null, array $properties=[]): array
    {
        $checks=0;
        $hook=$this->known;
        $frontend=$this->frontend;
        $guardChecks=[];
        $embedded=0;
        foreach ($this->pageSteps($chain) as $call) {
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
            if ($guard=$call->getAttribute('scriptSubset')) {
                [$read,$values,$line]=$guard;
                $out[]='assert!(browser_script_subset('.$this->pageRead($read,$input).', &['.implode(',',$values).
                    '])?, "unexpected script values at PHP line '.$line.'");';
                $checks++;
                continue;
            }
            if ($guard=$call->getAttribute('strictText')) {
                [$read,$expected,$line]=$guard;
                $out[]='assert_eq!('.$this->pageRead($read,$input).', '.$input($expected).', "page text at PHP line '.$line.'");';
                $checks++;
                continue;
            }
            if ($binding=$call->getAttribute('mediaBinding')) {
                [$id,$rhs]=$binding;
                $out[]='let '.$id.' = '.$input($rhs).';';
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
            if ($poll=$call->getAttribute('discardVisibility')) {
                $out[]='let _='.$this->visibleProbe($poll,$input).';';
                continue;
            }
            if ($choice=$call->getAttribute('chooseSelector')) {
                [$id,$test,$yes,$no]=$choice;
                $out[]='let '.$id.'=text(if '.$test.' { '.quoteRs($yes).' } else { '.quoteRs($no).' });';
                continue;
            }
            if ($poll=$call->getAttribute('requireVisible')) {
                $out[]='if !'.$this->visibleProbe($poll,$input).' { return Err("option not visible after '.$poll[1].' ms".into()); }';
                continue;
            }
            if ($range=$call->getAttribute('fillRange')) {
                // PHP range(0, -1) descends through both indices if the
                // fields disappeared between the readiness check and count.
                $out[]=$this->driver('let fields=tab.locator('.quoteRs($range[0]).'); '.
                    'let size=TestApp::locator_count(&fields).await?.min(100) as i32; '.
                    'for index in (0..size.max(1)).chain((size==0).then_some(-1)) { '.
                    'fields.nth(index).fill('.quoteRs($range[1]).', None).await?; } Ok::<(),laravel_browser::playwright_rs::Error>(())').';';
                continue;
            }
            if ($rows=$call->getAttribute('indexedRows')) {
                [$size,$prefix,$diagnosis]=$rows;
                $this->usesOperations=true;
                $guardChecks[]=$checks;
                $out[]='let _row_count='.$size.';';
                $out[]='if _row_count==0 { return Err(format!("{}{}", '.$prefix.', '.$diagnosis.').into()); }';
                $out[]='for _row_index in 0.._row_count {';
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
                if ($click=$call->getAttribute('retryClick')) $this->emitSteps([$click],$out,$input,false);
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$interval.').min(deadline.saturating_duration_since(std::time::Instant::now()))).await; } }';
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
                if ($kind==='end') {
                    // The expression compiler may emit locals. Keep them inside
                    // the failure branch, after the final attempt.
                    $this->usesOperations=true;
                    $out[]='} if !chosen {';
                    $message=$input($data);
                    $out[]='return Err(browser_string('.$message.')?.into()); } }';
                    continue;
                }
                $out[]=match($kind) {
                    'begin'=>'{ let mut chosen=false; for _ in 0..'.$data.' {',
                    'already'=>'if '.$data.' { chosen=true; break; }',
                    'poll'=>'let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$data[1].'); '.
                        'while std::time::Instant::now()<deadline { if '.$data[0].' { chosen=true; break; } '.
                        'tokio::time::sleep(std::time::Duration::from_millis('.$data[2].').min(deadline.saturating_duration_since(std::time::Instant::now()))).await; } if chosen { break; }',
                    'visible'=>'if '.$this->visibleProbe($data,$input).' {',
                    'probe','directProbe'=>'if '.$this->scriptProbe($data,$input).' { chosen=true; break; }'.
                        ($kind==='probe' ? ' }' : ''),
                    'chosen'=>'chosen=true; break; }',
                };
                continue;
            }
            if ($loop=$call->getAttribute('dismissLoop')) {
                [$condition,$timeout,$interval,$capture,$during]=$loop;
                $out[]='if '.$condition.' { let deadline=std::time::Instant::now()+std::time::Duration::from_millis('.$timeout.');';
                $out[]='while std::time::Instant::now()<deadline && '.$during.' {';
                $out[]=$this->operation($call,'tab',$input);
                $out[]='tokio::time::sleep(std::time::Duration::from_millis('.$interval.').min(deadline.saturating_duration_since(std::time::Instant::now()))).await; }';
                $out[]='if '.$condition.' { '.$this->screenshot($capture).' return Err("overlay still visible after '.$timeout.' ms".into()); } }';
                continue;
            }
            if ($loop=$call->getAttribute('zeroLoop')) {
                $out[]='let _ = '.$this->scriptProbe($loop,$input,true).';';
                continue;
            }
            if ($loop=$call->getAttribute('scriptLoop')) {
                $probe=$this->scriptProbe($loop,$input);
                $capture=$call->getAttribute('timeoutCapture');
                $out[]='if !'.$probe.' { '.($capture ? $this->screenshot($capture) : '');
                if ($failure=$call->getAttribute('scriptFailure')) {
                    [$script,$message]=$failure;
                    $out[]='let menu_observed=Text(browser_script(&page,'.quoteRs($script).'.into()).await?.concat_bytes()?);';
                    $reason=$input($message);
                    $out[]='return Err(browser_string('.$reason.')?.into()); }';
                } else {
                    $out[]='return Err("browser script timed out after '.$loop[1].' ms".into()); }';
                }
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
            if ($snapshot=$call->getAttribute('pathSnapshot')) {
                $this->usesOperations=true;
                $out[]='let '.$snapshot[0].' = '.$snapshot[1].'.to_owned();';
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
                if (is_string($condition) && str_contains($condition,'browser_script(')) {
                    $this->usesOperations=true;
                }
                $deadline = 'assert!(std::time::Instant::now() < deadline, "browser wait timed out after '.$timeout.' ms at PHP line '.$call->getStartLine().'");';
                if ($call->hasAttribute('failureScript')) {
                    $this->usesOperations=true;
                    $script=quoteRs($call->getAttribute('failureScript'));
                    $deadline='if std::time::Instant::now() >= deadline { let detail=browser_script(&page,'.$script.
                        '.into()).await?; return Err(format!("browser wait timed out after '.$timeout.' ms at PHP line '.
                        $call->getStartLine().': {:?}",detail).into()); }';
                }
                if ($failureRead=$call->getAttribute('failureRead')) {
                    [$detail,$from,$to]=$failureRead;
                    $deadline='if std::time::Instant::now() >= deadline { let detail=browser_string('.
                        $this->pageRead($detail,$input).')?.replace('.quoteRs($from).', '.quoteRs($to).'); '.
                        'return Err(format!("browser wait timed out after '.$timeout.' ms: {}", detail).into()); }';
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
                if ($count=$call->getAttribute('observedCount')) {
                    $out[]='        let _observed_count='.$count.';';
                }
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
                if ($failure=$call->getAttribute('rejectionGuard')) {
                    [$visible,$read,$snapshot,$message]=$failure;
                    $out[]='        if '.$visible.' { let _rejection=browser_string('.$this->pageRead($read,$input).
                        ')?; '.$this->screenshot($snapshot).' return Err('.$message.'.into()); }';
                }
                if ($step=$call->getAttribute('onMiss')) $out[]='        let _='.$input($step).';';
                $out[]='        tokio::time::sleep(std::time::Duration::from_millis('.$interval.').min(deadline.saturating_duration_since(std::time::Instant::now()))).await;';
                if ($immediate) $out[]='        '.$deadline;
                $out[]='    }';
                $out[]='}';
                continue;
            }
            if ($call->hasAttribute('frontendPath')) {
                must(!$call->hasAttribute('platformPath') || $this->platform,$call,'expected platform role');
                $path=$call->getAttribute('frontendPath');
                if (is_string($path)) $this->recordRoute($path);
                if (!is_string($path)) $this->usesOperations=true;
                $target=is_string($path) ? quoteRs($path) : '&browser_string('.$input($path).')?';
                $out[]=$this->frontendNavigation($target,$call->getAttribute('gotoOptions'));
                continue;
            }
            if (in_array($method,self::ACTIONS,true)) {
                if (in_array($method,['script','evaluate'],true)) {
                    must($objectHandle || ($call===end($chain) && $dest===null),$call,'script result is not a page');
                }
                $out[]=$this->operation($call,'tab',$input);
                $checks+=$this->operationChecks($call,$embedded);
                continue;
            }
            if ($method==='withinFrame') {
                [$selector,$callback]=argsOf($call,2);
                $selector=$this->argument($selector);
                must($selector instanceof S\String_ && explicitBrowserSelector($selector->value),$call,'expected explicit iframe selector');
                $this->usesOperations=true;
                $out[]='{';
                $out[]=$this->driver('tab.wait_for_load_state(Some(pw::WaitUntil::NetworkIdle)).await').';';
                $out[]=$this->driver($this->target($selector).'.wait_for(pw::WaitForOptions::builder().state(pw::WaitForState::Attached).build()).await').';';
                $out[]='let element='.$this->driver('tab.query_selector('.quoteRs($selector->value).').await').'.ok_or("missing iframe element")?;';
                $out[]='let frame=laravel_browser::run(async move { element.content_frame().await }).await?.ok_or("expected an iframe")?;';
                ++$checks;
                $scope=clone $this;
                $scope->frameScope=true;
                foreach ($call->getAttribute('callbackActions') ?? self::callbackActions($callback,$method) as $actions) {
                    foreach ($scope->pageSteps($actions) as $step) {
                        $out[]=$scope->frameAction($step,$input);
                        $checks+=$this->operationChecks($step,$embedded);
                    }
                }
                $out[]='}';
                continue;
            }
            if ($method==='withKeyDown') {
                [$key,$callback]=argsOf($call,2);
                $key=$this->argument($key);
                $out[]=$this->keyboardStep($key,true);
                $out[]='let _held_key = catch_case(async {';
                foreach ($call->getAttribute('callbackActions') ?? self::callbackActions($callback,$method) as $actions) {
                    [1=>$count,'embedded'=>$inner]=$this->emitSteps($actions,$out,$input,false);
                    $checks+=$count;
                    $embedded+=$inner;
                }
                $out[]='Ok(()) }).await;';
                $out[]=$this->keyboardStep($key,false);
                $out[]='match _held_key { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) }';
                continue;
            }
            if ($method==='assertRoute') {
                $args=argsOf($call,count($call->args));
                must(count($args)===1 || count($args)===2,$call,'expected a route name and optional parameters');
                $route=new E\FuncCall(new Name('route'),[
                    new PhpParser\Node\Arg($this->argument($args[0])),
                    new PhpParser\Node\Arg($args[1] ?? new E\Array_()),
                    new PhpParser\Node\Arg(new E\ConstFetch(new Name('false'))),
                ],$call->getAttributes());
                $this->usesOperations=true;
                $out[]=self::pathCheck('&browser_string('.$input($route).')?');
                ++$checks;
                continue;
            }
            if ($method==='navigate') {
                $out[]=$this->pageNavigation($call,$input,$hook);
                continue;
            }
            if ($method==='wait') {
                [$seconds]=argsOf($call,1);
                if ($this->served && !$seconds instanceof S\Int_ && !$seconds instanceof S\Float_) {
                    $out[]='tokio::time::sleep(std::time::Duration::from_millis(('.$input($seconds).'.number()? * 1000.0) as u64)).await;';
                    continue;
                }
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
                    $target=quoteRs($selector->value);
                    $isExplicit=explicitBrowserSelector($selector->value);
                } else {
                    $this->usesOperations=true;
                    $out[]='let _selector = browser_string('.$input($selector).')?;';
                    $target='&_selector';
                    $isExplicit=null;
                }
                $check=in_array($method,['assertVisible','assertMissing'],true) ? 'assert_visibility' : 'assert_enabled';
                $positive=in_array($method,['assertVisible','assertEnabled'],true) ? 'true' : 'false';
                $poll=$call->getAttribute('visibilityPoll');
                must(!$poll || $isExplicit!==false,$call,'expected explicit state selector');
                if ($poll && $isExplicit===null) $out[]='if !browser_explicit(&_selector) { return Err("expected explicit state selector".into()); }';
                // A test id, an id, a name or a text, as Pest finds it.
                $guessed='browser_state(&page, '.$target.', '.($check==='assert_enabled' ? 'true' : 'false').', '.$positive.').await?;';
                if ($isExplicit===false) {
                    $this->usesOperations=true;
                    $out[]=$guessed;
                    ++$checks;
                    continue;
                }
                if ($poll) {
                    if ($method==='assertMissing') {
                        $out[]='browser.wait_until_gone(&page, '.$target.', '.$poll[0].', '.$poll[1].').await;';
                        continue;
                    }
                    $out[]='browser.poll_visibility(&page, '.$target.', '.$poll[0].', '.$poll[1].').await;';
                }
                $step='browser.'.$check.'(&page, '.$target.', '.$positive.').await;';
                $out[]=$poll || $isExplicit ? $step : 'if browser_explicit(&_selector) { '.$step.' } else { '.$guessed.' }';
                ++$checks;
                continue;
            }
            $mapping=['press'=>'press','click'=>'click','fill'=>'fill','assertSee'=>'assert_see','assertDontSee'=>'assert_dont_see','assertPathIs'=>'assert_path','assertUrlIs'=>'url'];
            must(isset($mapping[$method]),$call,"unsupported method ".$method);
            if (in_array($method,['click','press'],true) && count($call->args)===2 &&
                !($method==='press' && $call->args[1]->value instanceof S\String_)) {
                // Webpage::click and press accept a nullable Playwright options array.
                [$target,$options]=argsOf($call,2);
                $target=$this->argument($target);
                $options=$this->argument($options);
                if (($options instanceof E\ConstFetch && strtolower((string)$options->name)==='null') ||
                    ($options instanceof E\Array_ && !$options->items)) {
                    $call=clone $call;
                    $call->args=[new PhpParser\Node\Arg($target)];
                } else {
                    must($target instanceof S\String_,$call,'expected literal click target');
                    $selector=$target->value;
                    $click=new E\MethodCall($call->var,'click',[new PhpParser\Node\Arg(new S\String_($selector)),
                        new PhpParser\Node\Arg($options)],$call->getAttributes());
                    $out[]=$this->operation($click,'tab',$input);
                    continue;
                }
            }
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
            // A path has no query: one that asks for it holds nowhere.
            if ($method==='assertPathIs' && $args[0] instanceof S\String_ && strpbrk($args[0]->value,'*?#')!==false) {
                $out[]=$this->awaitPattern('location.pathname',lit($args[0]));
                continue;
            }
            if (($method==='assertPathIs' || $method==='assertUrlIs' && $this->served && !$hook) && !$args[0] instanceof S\String_) {
                $this->written=[];
                $step=$this->computedLocation($method,$this->computed($args[0]));
                $out[]=$this->withValues($step,$input);
                $this->written=null;
                continue;
            }
            if($method==='assertUrlIs'){
                must(!$frontend,$call,'frontend URL needs an explicit origin');
                $out[]=$this->assertLocalUrl(pathOf($args[0],$hook));
                continue;
            }
            // A field without a selector is the one with that id, or that name.
            if ($method==='fill' && !($args[0] instanceof S\String_ && explicitBrowserSelector($args[0]->value))) {
                $out[]=$this->operation($call,'tab',$input);
                continue;
            }
            if (in_array($method,['click','press'],true) && !$args[0] instanceof S\String_) {
                $this->usesOperations=true;
                $out[]='let _selector = browser_string('.$input($args[0]).')?;';
                $out[]='browser_click(&page, &_selector).await?;';
                continue;
            }
            if ($method==='assertSee' || $method==='assertDontSee') {
                $out[]=$this->textAssertion($method,$args[0],$input);
                continue;
            }
            if ($method==='fill' && !$args[1] instanceof S\String_) {
                $arg=$input($args[1]);
                $out[]='let Text(_input) = '.$arg.' else { return Err("expected browser string".into()); };';
                $out[]='page.fill('.quoteRs(lit($args[0])).', std::str::from_utf8(&_input)?).await;';
                continue;
            }
            $values=array_map('lit',$args);
            if(in_array($method,['click','press'],true) && !explicitBrowserSelector($values[0])){
                // By id, name or whole text, and the first of several, as Pest finds it.
                $this->usesOperations=true;
                $out[]='browser_click(&page, '.quoteRs($values[0]).').await?;';
                continue;
            }
            $out[]=$method==='assertPathIs' ? self::pathCheck(quoteRs($values[0])) :
                'page.'.$mapping[$method].'('.implode(', ',array_map('quoteRs',$values)).').await;';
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
        array $lines, int $checks, int $calls, bool $disk, array $symbols=[]): array
    {
        [$number,$row] = array_pad(explode('_',$index,2),2,null);
        // The next test takes the page of this one.
        if ($this->contextPair && $number==='0') $lines[]='retained.set(page.playwright().clone()).map_err(|_| "duplicate page capture")?;';
        if ($this->served) $lines=self::hoistRoles(self::lateVisits($lines,$symbols,$line));
        if (array_filter($this->fakes) && $this->frontend===null) throw new DomainException('browser fake without a visit');
        // A request could call it while Rust waits for the browser, and not for PHP. A portable file runs its closures itself.
        if ($this->served && !$this->portable && array_any($lines,static fn($line)=>str_contains(str_replace('app.register('.self::NOW,'',$line),'app.register(')))
            throw new DomainException("line $line a closure that the application keeps");
        if ($calls && $calls===count($this->setup)) {
            $lines = array_diff($lines,$this->setup);
            $calls = 0;
            $disk = false;
        }
        $id = 'pest_'.($number+1).'_'.
            trim(substr(preg_replace('/[^a-z0-9]+/','_',strtolower($title)),0,64),'_');
        if ($row!==null) $id .= '_row_'.($row+1);
        if ($calls) array_unshift($lines,'let mut app = services(&browser)?;');
        if ($disk) array_unshift($lines,'let _disk_guard = FAKE_DISK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);');
        if ($this->snapshots) {
            // Pest names snapshots using the evaluable test name and dataset label.
            $name=preg_replace('/[^a-zA-Z0-9_\x80-\xff]/','_',str_replace('_','__',$label));
            $source=str_replace(chr(92),'/',$this->filename ?? 'BrowserTest.php');
            $source=str_contains('/'.$source,'/tests/') ? substr('/'.$source,strrpos('/'.$source,'/tests/')+7) : basename($source);
            $stem=preg_replace('/\.php$/D','',$source);
            if (array_intersect(explode('/',$stem),['','.','..'])) throw new DomainException("line $line invalid snapshot path");
            array_unshift($lines,'let _snapshots = laravel_testing::ScreenshotSnapshots::new('.quoteRs($stem).', '.quoteRs($name).');');
        }
        $parameter='';
        if ($this->contextPair) {
            $parameter=', retained: &std::sync::OnceLock<laravel_browser::playwright_rs::protocol::Page>';
        }
        $lines[] = $calls ? 'app.finish()' : 'Ok(())';
        $code = "pub(super) async fn $id(browser: TestApp$parameter) -> Result<()> {\n    let _ = &browser;\n    ".implode("\n    ",$lines)."\n}";
        $engine=[];
        if ($this->portable) $engine=$this->bothEngines($code);
        elseif (self::directRequested()) {
            $gap=$this->directGap($code);
            if ($this->contextPair) $this->pairGap=$gap;
            if ($gap===null) $code=$this->onDirectEngine($code);
            $this->direct=$this->direct || $gap===null;
            $engine=$gap===null ? ['engine'=>'direct'] : ['engine'=>'playwright','engine_reason'=>$gap];
        }
        return [['line'=>$line,'source'=>$title,'pest_name'=>$label,'rust'=>$id,'assertions'=>$checks,
            'status'=>'generated','calls'=>$calls]+$engine+($this->runtimeSkip ? ['runtime_skip'=>true] : [])+
            ($this->platform ? ['platform_host'=>true] : [])+($this->routes ? ['frontend_routes'=>array_keys($this->routes)] : [])+
            (array_filter($this->fakes) ? ['backend'=>'php'] : []),$code];
    }

    public function suite(string $body, string $bindings, string $strict, array &$cases): string
    {
        if ($body==='') return '';
        if ($this->portable) return $this->portableSuite($body,$bindings,$strict,$cases);
        $module = 'pest_cases_'.substr(hash('sha256',$body),0,12);
        $wrappers = [];
        $services = false;
        foreach ($cases as $index=>&$row) {
            if ($row['status']!=='generated') continue;
            $id = $row['rust'];
            $attribute = '#[laravel_test]';
            if ($this->served || $row['calls'] || isset($row['backend'])) {
                $services = $services || $row['calls'];
                $attribute = $this->served ? '#[laravel_test(only = "case")]' : '#[laravel_test(only = "php")]';
                $row['backend'] = 'php';
            }
            unset($row['calls']);
            if ($this->contextPair && $index===1) {
                if (isset($cases[0]['backend'])) $row['backend']='php';
                $row['prerequisite_line']=$cases[0]['line'];
                $wrappers[]=$this->contextWrapper($module,$cases[0]['rust'],$id,isset($row['backend']));
                continue;
            }
            $limit=BrowserWait::$timeout===5000 ? '' : '    laravel_testing::set_wait_limit('.BrowserWait::$timeout.");\n";
            $extra=$this->contextPair ? ', &std::sync::OnceLock::new()' : '';
            $wrappers[] = "$attribute\nasync fn $id(app: TestApp) {\n$limit    {$module}::$id(app$extra).await.expect(\"Pest case\");\n}";
        }
        $files=$services ? array_filter(['bindings.php'=>$bindings,'strict.php'=>$strict,'adapter.php'=>file_get_contents(__DIR__.'/unit/adapter.php'),
            'page-server.php'=>$this->served ? file_get_contents(__DIR__.'/unit/page-server.php') : '',
            'project.php'=>str_contains($bindings,"__DIR__.'/project.php'") ? file_get_contents(__DIR__.'/unit/project.php') : '']+($this->served ? ProjectFunctions::given()->files : []),'strlen') : [];
        $end=$this->served ? '    Application::served(dir, '.quoteRs(testFileName($this->filename)).')' : '    Application::browser(dir, browser.fixture_directory()?)';
        $start=fn(array $files)=>"\nfn services(".($this->served ? '_browser' : 'browser').": &TestApp) -> Result<Application> {\n".
            '    let dir = CaseDirectory::create()?;'."\n".implode('',array_map(
                static fn($name,$content)=>'    std::fs::write(dir.0.join("'.$name.'"), '.$content.")?;\n",array_keys($files),$files))."$end\n}\n";
        // An inactive test of the module is a test with the name of the module.
        if (self::$programs!==null && !str_contains($body,'#[test]')) {
            $runtime=$this->runtime(true,true,true);
            $id='pest_runtime_'.substr(hash('sha256',$runtime),0,12);
            self::$programs[$id]['runtime'] ??= $runtime;
            // Two files with the same tests have the same name.
            $count=count(self::$programs[$id]['modules'] ?? []);
            $written=[];
            foreach ($files as $name=>$content) $written[$name]=in_array($name,['bindings.php','strict.php'],true) ? quoteRs($content) : strtoupper(strtr($name,'.-','__'));
            foreach (array_diff_key($files,['bindings.php'=>1,'strict.php'=>1]) as $name=>$content)
                self::$programs[$id]['files'][$name]='const '.strtoupper(strtr($name,'.-','__')).': &str = '.quoteRs($content).";\n";
            self::$programs[$id]['modules'][]="pub(crate) mod {$module}_$count {\n#[allow(unused_imports)]\nuse super::*;\n".($services ? $start($written) : '').
                preg_replace('/^pub\(super\) async fn /m','pub(crate) async fn ',SharedFunctions::of(foldRows($body)))."\n}\n";
            return "use super::$id::{$module}_$count as $module;\n".implode("\n",$wrappers);
        }
        $runtime=$this->runtime(str_contains($body,'try_page(') || str_contains($body,'browser_thrown('),$this->usesOperations || str_contains($body,'browser_script(&page,'),
            str_contains($body,'browser_accessibility(&page,'));
        if ($services) $runtime.=$start(array_map(quoteRs(...),$files));
        return implode("\n",$wrappers)."\nmod $module {\n#![forbid(unsafe_code)]\n#![allow(dead_code)]\n\n".$runtime."\n#[allow(unused_imports)]\nuse super::*;\n".SharedFunctions::of(foldRows($body))."\n}";
    }

    // The files of one program share what their tests call: null when each file has its own. By name: its code, the
    // PHP files that every case writes, and the tests of each file, which are inside to reach what it has private.
    private static ?array $programs=null;

    public static function shareRuntime(): void
    {
        self::$programs=[];
    }

    // What one file gave to the programs, for the process that writes them all, and none here.
    public static function takePrograms(): array
    {
        if (self::$programs===null) return [];
        $given=self::$programs;
        self::$programs=[];
        return $given;
    }

    // The code of a file that another process translated: its tests are the next ones of their program.
    public static function addPrograms(string $body, array $given): string
    {
        foreach ($given as $id=>$program) {
            self::$programs[$id]['runtime'] ??= $program['runtime'];
            self::$programs[$id]['files']=($program['files'] ?? [])+(self::$programs[$id]['files'] ?? []);
            foreach ($program['modules'] ?? [] as $own=>$code) {
                $next=count(self::$programs[$id]['modules'] ?? []);
                if (!preg_match('/^pub\(crate\) mod (pest_cases_[0-9a-f]+)_'.$own.' \{/',$code,$name)) throw new RuntimeException('Expected the module of a file');
                self::$programs[$id]['modules'][]="pub(crate) mod $name[1]_$next {".substr($code,strlen($name[0]));
                $body=str_replace("use super::$id::$name[1]_$own as $name[1];","use super::$id::$name[1]_$next as $name[1];",$body);
            }
        }
        return $body;
    }

    // What the files written since shareRuntime() share.
    public static function sharedRuntime(): string
    {
        $code='';
        foreach (self::$programs ?? [] as $id=>$shared) {
            $code.="mod $id {\n#![forbid(unsafe_code)]\n#![allow(dead_code)]\n\n".$shared['runtime'].implode('',$shared['files'] ?? []).
                "#[allow(unused_imports)]\nuse super::*;\n".implode('',$shared['modules'])."}\n";
        }
        self::$programs=null;
        return $code;
    }

    private function runtime(bool $tries, bool $operations, bool $accessibility): string
    {
        $runtime=file_get_contents(__DIR__.'/unit/runtime.rs').file_get_contents(__DIR__.'/browser-runtime.rs');
        if ($tries) $runtime.=file_get_contents(__DIR__.'/browser-try.rs');
        if ($operations) $runtime.=file_get_contents(__DIR__.'/browser-ops.rs').($accessibility ? file_get_contents(__DIR__.'/browser-accessibility.rs') : '');
        return $runtime.($this->direct ? $this->directModule(str_contains($runtime,'fn browser_script(')) : '');
    }
}

// tests/Browser/LoginTest.php, whatever the folder of the project.
function testFileName(?string $path): string
{
    $path=str_replace(chr(92),'/',$path ?? 'tests/BrowserTest.php');
    return ($at=strrpos('/'.$path,'/tests/'))===false ? basename($path) : substr('/'.$path,$at+1);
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
