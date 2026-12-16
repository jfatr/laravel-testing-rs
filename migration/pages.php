<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier};

// Page objects are explicit compiler inputs. Never require their PHP source.
function browserPageSources(): array
{
    $files = getenv('LARAVEL_TEST_PAGES');
    if ($files===false || $files==='') return [];
    $sources = [];
    foreach (explode(PATH_SEPARATOR,$files) as $path) {
        if (!is_file($path) || !is_readable($path)) throw new RuntimeException('Missing page object source');
        $source = file_get_contents($path);
        if ($source===false) throw new RuntimeException('Cannot read page object source');
        $sources[hash('sha256',$source)] = $source;
    }
    ksort($sources);
    return $sources;
}

function browserSourceHashes(array $sources): array
{
    $hashes = array_keys($sources);
    if ($adapter = browserRoleSource()) $hashes[] = hash_file('sha256',$adapter);
    return $hashes;
}

function browserPageInputs(): array
{
    $sources = browserPageSources();
    return [$sources ? new BrowserPages($sources) : null,browserSourceHashes($sources)];
}

final class BrowserPages
{
    private array $classes = [];

    public function __construct(array $sources)
    {
        global $parser;
        foreach ($sources as $source) {
            $nodes = $this->resolve($parser->parse($source) ?? []);
            foreach ($nodes as $node) {
                if ($node instanceof T\Declare_ && !$node->stmts) continue;
                foreach ($node instanceof T\Namespace_ ? $node->stmts : [$node] as $class) {
                    if ($class instanceof T\Use_ || $class instanceof T\GroupUse || $class instanceof T\Nop) continue;
                    must($class instanceof T\Class_ && $class->name,$class,'expected page class');
                    $name = (string)$class->namespacedName;
                    must(!isset($this->classes[$name]),$class,'duplicate page class');
                    $this->classes[$name] = $class;
                }
            }
        }
    }

    public function resolve(array $nodes): array
    {
        $resolver = new PhpParser\NodeVisitor\NameResolver(null,['replaceNodes'=>false]);
        return (new PhpParser\NodeTraverser($resolver))->traverse($nodes);
    }

    private function name(Name $name): string
    {
        return (string)$name->getAttribute('resolvedName',$name);
    }

    public function construct(E\New_ $new, ?string $page): array
    {
        [$input] = argsOf($new,1);
        must($new->class instanceof Name && $page!==null && $input instanceof E\Variable &&
            $input->name===$page,$new,'expected current browser page');
        $name = $this->name($new->class);
        $lineage = [];
        $ctor = null;
        while (true) {
            $class = $this->classes[$name] ?? null;
            must($class && !isset($lineage[$name]) && !$class->getTraitUses() &&
                !$class->getMethod('__destruct') && !$class->getMethod('__call') &&
                ($lineage || !$class->isAbstract()),$new,'unsupported page class '.$name);
            $lineage[$name] = $class;
            $ctor ??= $class->getMethod('__construct');
            if (!$class->extends) break;
            $name = $this->name($class->extends);
        }
        must($ctor && $ctor->isPublic() && $ctor->stmts===[] && count($ctor->params)===1,$new,'expected empty page constructor');
        $field = $ctor->params[0];
        must($field->flags && !$field->byRef && !$field->variadic && empty($field->hooks) &&
            (!$field->type || ($field->type instanceof Name &&
                $this->name($field->type)==='Pest\\Browser\\Api\\PendingAwaitablePage')),
            $ctor,'expected promoted browser page');
        return [$lineage,$field->var->name];
    }

    private function parameters(T\ClassMethod $method, array $args, E $call): array
    {
        must(count($args)<=count($method->params),$call,'extra page argument');
        $params = [];
        foreach ($method->params as $i=>$param) {
            $value = $args[$i] ?? $param->default;
            $kind = match (true) {
                $value instanceof S\String_=>'string',
                $value instanceof S\Int_=>'int',
                $value instanceof S\Float_=>'float',
                default=>null,
            };
            must(!$param->byRef && !$param->variadic && $kind &&
                (!$param->type || ($param->type instanceof Identifier &&
                    ((string)$param->type===$kind || ((string)$param->type==='float' && $kind==='int')))),
                $call,'expected literal page parameter');
            $params[$param->var->name] = $value;
        }
        return $params;
    }

    // Resolve self:: in the defining class, even when a subclass overrides
    // a helper. Only pure, single-return builders are evaluated.
    private function literal(E $expr, T\Class_ $class, array $params, int $depth=0): E
    {
        must($depth<24,$expr,'recursive page expression');
        if ($expr instanceof E\Variable && is_string($expr->name) && isset($params[$expr->name])) return $params[$expr->name];
        if ($expr instanceof S\String_ || $expr instanceof S\Int_ || $expr instanceof S\Float_) return $expr;
        if ($expr instanceof E\BinaryOp\Concat || $expr instanceof S\InterpolatedString) {
            $parts = $expr instanceof E\BinaryOp\Concat ? [$expr->left,$expr->right] : $expr->parts;
            $text = '';
            foreach ($parts as $part) {
                $value = $part instanceof PhpParser\Node\InterpolatedStringPart ? $part
                    : $this->literal($part,$class,$params,$depth+1);
                must(!$value instanceof S\Float_,$expr,'float in page selector');
                $text .= $value->value;
                must(strlen($text)<=65536,$expr,'page selector too long');
            }
            return new S\String_($text);
        }
        if (($expr instanceof E\ClassConstFetch || $expr instanceof E\StaticCall) &&
            $expr->class instanceof Name && (string)$expr->class==='self' && $expr->name instanceof Identifier) {
            $owner = $class;
            while ($owner) {
                if ($expr instanceof E\ClassConstFetch) {
                    foreach ($owner->getConstants() as $group) foreach ($group->consts as $constant) {
                        if ((string)$constant->name!==(string)$expr->name) continue;
                        must($owner===$class || !$group->isPrivate(),$expr,'private page constant');
                        return $this->literal($constant->value,$owner,[],$depth+1);
                    }
                } elseif ($method = $owner->getMethod((string)$expr->name)) {
                    must($method->isStatic() && !$method->byRef && ($owner===$class || !$method->isPrivate()) &&
                        $method->returnType instanceof Identifier && (string)$method->returnType==='string' &&
                        count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                        $method->stmts[0]->expr,$expr,'expected pure selector builder');
                    $args = [];
                    foreach (argsOf($expr,count($expr->args)) as $arg) {
                        $args[] = $this->literal($arg,$class,$params,$depth+1);
                    }
                    $bound = $this->parameters($method,$args,$expr);
                    $result = $this->literal($method->stmts[0]->expr,$owner,$bound,$depth+1);
                    must($result instanceof S\String_,$expr,'expected string selector');
                    return $result;
                }
                $owner = $owner->extends ? ($this->classes[$this->name($owner->extends)] ?? null) : null;
            }
        }
        throw new DomainException('line '.$expr->getStartLine().' unsupported page argument');
    }

    private function method(array $classes, E\MethodCall $call, int $arity): T\ClassMethod
    {
        must($call->var instanceof E\Variable && $call->var->name==='this' &&
            $call->name instanceof Identifier,$call,'expected local visibility helper');
        foreach ($classes as $class) {
            $fn = $class->getMethod((string)$call->name);
            if (!$fn) continue;
            must(!$fn->isStatic() && !$fn->isPrivate() && !$fn->byRef && count($fn->params)===$arity &&
                !$fn->isAbstract(),$call,'unsupported visibility helper');
            return $fn;
        }
        throw new DomainException('unknown visibility helper');
    }

    private function onField($expr, string $field, string $method): bool
    {
        return $expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
            (string)$expr->name===$method && $expr->var instanceof E\PropertyFetch &&
            $expr->var->name instanceof Identifier && (string)$expr->var->name===$field &&
            $expr->var->var instanceof E\Variable && $expr->var->var->name==='this';
    }

    private function clock($expr): bool
    {
        if (!called($expr,['microtime'])) return false;
        [$flag] = argsOf($expr,1);
        return $flag instanceof E\ConstFetch && strtolower((string)$flag->name)==='true';
    }

    private function handle(array $classes, string $field, E\MethodCall $call): void
    {
        argsOf($call,0);
        $body = $this->method($classes,$call,0)->stmts;
        $result = array_pop($body);
        must($result instanceof T\Return_,$call,'unsupported page handle');
        $read = $result->expr;
        if ($body) {
            $set = $body[0]->expr ?? null;
            must(count($body)===1 && $body[0] instanceof T\Expression && $set instanceof E\Assign &&
                $set->var instanceof E\Variable && is_string($set->var->name) && $set->var->name!=='this' &&
                $read instanceof E\Variable && $read->name===$set->var->name,$call,'unsupported page handle');
            $read = $set->expr;
        }
        must($this->onField($read,$field,'page') && !$read->args,$call,'unsupported page handle');
    }

    private function frontend(E\MethodCall $call, array $classes, string $field, T\Class_ $class, array $params): E
    {
        $this->handle($classes,$field,$call->var);
        [$url] = argsOf($call,1);
        $base = $url instanceof E\BinaryOp\Concat ? $url->left : null;
        must($base instanceof E\StaticCall && $base->class instanceof Name &&
            $this->name($base->class)==='Tests\\Support\\BrowserEnv' &&
            $base->name instanceof Identifier && (string)$base->name==='frontendUrl' &&
            !$base->args,$call,'unsupported frontend origin');
        $step = clone $call;
        $step->setAttribute('frontendPath',pathOf($this->literal($url->right,$class,$params),false));
        return $step;
    }

    // Only collapse a probe whose entire body reads visibility on the first
    // locator. A helper name alone cannot establish what the loop does.
    private function firstVisible(array $classes, string $field, E\MethodCall $probe): void
    {
        $fn = $this->method($classes,$probe,1);
        $param = $fn->params[0];
        must(!$param->byRef && !$param->variadic && $param->type instanceof Identifier &&
            (string)$param->type==='string' && count($fn->stmts)===2,$probe,'invalid visibility probe');
        [$setup,$result] = $fn->stmts;
        must($setup instanceof T\Expression && $setup->expr instanceof E\Assign &&
            $setup->expr->var instanceof E\Variable && is_string($setup->expr->var->name) &&
            $setup->expr->var->name!==$param->var->name && $setup->expr->expr instanceof E\MethodCall &&
            !$setup->expr->expr->args && $result instanceof T\Return_,$probe,'unsupported visibility setup');
        $this->handle($classes,$field,$setup->expr->expr);
        $local = $setup->expr->var->name;
        $this->locatorRead($result->expr,$local,$param->var->name,'isVisible',$probe);
    }

    private function locatorRead($read, string $local, string $selector, string $operation, E $probe): void
    {
        if ($read instanceof E\Cast\Bool_) $read = $read->expr;
        if ($read instanceof E\MethodCall && $read->name instanceof Identifier && (string)$read->name==='unstrict') {
            must($read->var instanceof E\Variable && $read->var->name===$local,$probe,'unexpected visibility scope');
            [$arrow] = argsOf($read,1);
            must($arrow instanceof E\ArrowFunction && !$arrow->params && !$arrow->byRef,$probe,'unsupported visibility callback');
            $read = $arrow->expr;
        }
        foreach ([$operation,'first','locator'] as $name) {
            must($read instanceof E\MethodCall && $read->name instanceof Identifier &&
                (string)$read->name===$name,$probe,'unsupported locator operation');
            if ($name==='locator') {
                [$key] = argsOf($read,1);
                must($key instanceof E\Variable && $key->name===$selector,$probe,'different locator argument');
            } else argsOf($read,0);
            $read = $read->var;
        }
        must($read instanceof E\Variable && $read->name===$local,$probe,'different locator receiver');
    }

    // Emit native Rust boolean expressions to retain PHP short-circuit order.
    private function condition(E $test, array $classes, string $field, T\Class_ $class, array $params, int $depth=0): string
    {
        must($depth<24,$test,'deep browser condition');
        if ($test instanceof E\BinaryOp\BooleanAnd || $test instanceof E\BinaryOp\BooleanOr) {
            $op = $test instanceof E\BinaryOp\BooleanAnd ? ' && ' : ' || ';
            $expression = $this->condition($test->left,$classes,$field,$class,$params,$depth+1).
                $op.$this->condition($test->right,$classes,$field,$class,$params,$depth+1);
            return $depth ? '('.$expression.')' : $expression;
        }
        if ($test instanceof E\BooleanNot) {
            return '!'.$this->condition($test->expr,$classes,$field,$class,$params,$depth+1);
        }
        must($test instanceof E\MethodCall,$test,'unsupported browser condition');
        $this->firstVisible($classes,$field,$test);
        [$arg] = argsOf($test,1);
        $query = lit($this->literal($arg,$class,$params));
        must($query!=='',$test,'empty locator');
        return 'app.first_visible(&page, '.quoteRs($query).').await';
    }

    private function guardedWait(array $body, array $classes, string $field, T\Class_ $class, array $params): E\MethodCall
    {
        $enabled = count($body)===4;
        $locals = $params;
        if ($enabled) {
            $setup = array_shift($body);
            $handle = $setup->expr ?? null;
            must($setup instanceof T\Expression && $handle instanceof E\Assign &&
                $handle->var instanceof E\Variable && is_string($handle->var->name) &&
                !isset($locals[$handle->var->name]) && $handle->expr instanceof E\MethodCall,
                $setup,'invalid wait handle');
            $this->handle($classes,$field,$handle->expr);
            $locals[$handle->var->name] = true;
        }
        [$init,$loop,$final] = $body;
        $set = $init->expr ?? null;
        $limit = $loop->cond;
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($locals[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name,
            $loop,'invalid wait deadline');
        $locals[$set->var->name] = true;
        $steps = $loop->stmts;
        if ($enabled) $assign = array_shift($steps);
        must(count($steps)===2,$loop,'unexpected wait actions');
        [$guard,$wait] = $steps;
        must($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && count($guard->stmts)===1 &&
            $guard->stmts[0] instanceof T\Return_ && $guard->stmts[0]->expr instanceof E\Variable &&
            $guard->stmts[0]->expr->name==='this' && $wait instanceof T\Expression &&
            $this->onField($wait->expr,$field,'wait'),$loop,'unsupported wait actions');
        if ($enabled) {
            $check = $assign->expr ?? null;
            must($assign instanceof T\Expression && $check instanceof E\Assign && $check->var instanceof E\Variable &&
                is_string($check->var->name) && !isset($locals[$check->var->name]) &&
                $guard->cond instanceof E\Variable && $guard->cond->name===$check->var->name,
                $loop,'invalid enabled guard');
            $strings = array_filter($params,static fn($arg)=>$arg instanceof S\String_);
            must(count($strings)===1,$loop,'expected one enabled selector');
            $key = array_key_first($strings);
            $this->locatorRead($check->expr,$handle->var->name,$key,'isEnabled',$check);
            $query = lit($params[$key]);
            must($query!=='',$loop,'empty enabled selector');
            $predicate = 'app.first_enabled(&page, '.quoteRs($query).').await';
        } else {
            $predicate = $this->condition($guard->cond,$classes,$field,$class,$params);
        }
        $error = $final instanceof T\Expression && $final->expr instanceof E\Throw_ ? $final->expr->expr : null;
        must($error instanceof E\New_ && $error->class instanceof Name &&
            $this->name($error->class)==='RuntimeException',$final,'expected wait timeout');
        [$message] = argsOf($error,1);
        $budget = $set->expr->right;
        if ($enabled && called($message,['sprintf'])) {
            [$format,$selector,$seconds] = argsOf($message,3);
            must($format instanceof S\String_ && $selector instanceof E\Variable && $selector->name===$key &&
                $seconds instanceof E\Variable && $budget instanceof E\Variable && $seconds->name===$budget->name,
                $final,'unexpected enabled timeout arguments');
        } else {
            // Timeout diagnostics may concatenate scalar parameters, never call application code.
            $this->diagnostic($message,$params);
        }
        [$interval] = argsOf($wait->expr,1);
        $timeout = $this->literal($budget,$class,$params);
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported wait duration');
        }
        $action = clone $wait->expr;
        $action->setAttribute('guardedWait',[$predicate,(int)round($timeout->value*1000),
            (int)round($interval->value*1000),$enabled]);
        return $action;
    }

    private function diagnostic(E $value, array $params): void
    {
        if ($value instanceof E\BinaryOp\Concat) {
            $this->diagnostic($value->left,$params);
            $this->diagnostic($value->right,$params);
            return;
        }
        must($value instanceof S\String_ || ($value instanceof E\Variable &&
            is_string($value->name) && isset($params[$value->name])),$value,'unsupported timeout message');
    }

    private function polling(array $body, array $classes, string $field, array $params): array
    {
        [$init,$loop,$final] = $body;
        $gone = $loop instanceof T\Do_;
        $set = $init->expr ?? null;
        if ($gone) {
            $guard = $loop->stmts[0] ?? null;
            must(count($loop->stmts)===2 && $guard instanceof T\If_ && !$guard->else && !$guard->elseifs &&
                count($guard->stmts)===1,$loop,'unsupported disappearance guard');
            $return = $guard->stmts[0];
            $wait = $loop->stmts[1];
            $test = $guard->cond;
            $limit = $loop->cond;
        } else {
            must(count($loop->stmts)===1 && $loop->cond instanceof E\BinaryOp\BooleanAnd,
                $loop,'unsupported wait condition');
            $return = $body[3];
            $wait = $loop->stmts[0];
            $test = $loop->cond->right;
            $limit = $loop->cond->left;
        }
        must($init instanceof T\Expression && $set instanceof E\Assign && $set->var instanceof E\Variable &&
            is_string($set->var->name) && !isset($params[$set->var->name]) &&
            $set->expr instanceof E\BinaryOp\Plus && $this->clock($set->expr->left) &&
            $limit instanceof E\BinaryOp\Smaller && $this->clock($limit->left) &&
            $limit->right instanceof E\Variable && $limit->right->name===$set->var->name &&
            $test instanceof E\BooleanNot && $test->expr instanceof E\MethodCall,$loop,'unsupported wait condition');
        $timeout = $set->expr->right;
        if ($timeout instanceof E\Variable && is_string($timeout->name)) $timeout = $params[$timeout->name] ?? null;
        $probe = $test->expr;
        $this->firstVisible($classes,$field,$probe);
        [$target] = argsOf($probe,1);
        must($wait instanceof T\Expression && $this->onField($wait->expr,$field,'wait') &&
            $return instanceof T\Return_ && $return->expr instanceof E\Variable &&
            $return->expr->name==='this' && $target instanceof E\Variable && is_string($target->name) &&
            isset($params[$target->name]) && $final instanceof T\Expression,$loop,'unsupported wait body');
        [$interval] = argsOf($wait->expr,1);
        if ($gone) {
            $error = $final->expr instanceof E\Throw_ ? $final->expr->expr : null;
            must($error instanceof E\New_ && $error->class instanceof Name &&
                $this->name($error->class)==='RuntimeException',$final,'expected timeout exception');
            [$message] = argsOf($error,1);
            if (!$message instanceof S\String_) {
                must(called($message,['sprintf']),$final,'unsupported timeout message');
                [$format,$key,$budget] = argsOf($message,3);
                must($format instanceof S\String_ && $key instanceof E\Variable && $key->name===$target->name &&
                    $budget instanceof E\Variable && $set->expr->right instanceof E\Variable &&
                    $budget->name===$set->expr->right->name,$final,'unsupported timeout arguments');
            }
            $final = new T\Expression(new E\MethodCall($wait->expr->var,'assertMissing',[new PhpParser\Node\Arg($target)]));
        } else {
            must($this->onField($final->expr,$field,'assertVisible'),$loop,'unsupported wait body');
            [$key] = argsOf($final->expr,1);
            must($key instanceof E\Variable && $key->name===$target->name,$loop,'different wait selector');
        }
        foreach ([$timeout,$interval] as $duration) {
            must(($duration instanceof S\Int_ || $duration instanceof S\Float_) &&
                $duration->value>=0.001 && $duration->value<=3600,$loop,'unsupported wait duration');
        }
        $final = clone $final;
        $final->expr = clone $final->expr;
        $final->expr->setAttribute('visibilityPoll',[(int)round($timeout->value*1000),(int)round($interval->value*1000)]);
        return [$final,$return];
    }

    public function expand(array $object, array $chain, bool $assigned, int $depth=0, ?T\Class_ $caller=null): array
    {
        [$classes,$field] = $object;
        $output = [];
        foreach ($chain as $index=>$call) {
            must($depth<12 && $call instanceof E\MethodCall && $call->name instanceof Identifier,
                $call,'unsupported or recursive page method');
            $method = null;
            $scope = $caller?->getMethod((string)$call->name)?->isPrivate() ? [$caller] : $classes;
            foreach ($scope as $class) {
                $method = $class->getMethod((string)$call->name);
                if ($method) break;
            }
            must($method && !$method->isStatic() && !$method->byRef && !$method->isAbstract() &&
                ($method->isPublic() || ($depth && ($method->isProtected() || $class===$caller))) &&
                !str_starts_with((string)$method->name,'__'),$call,'unsupported page method '.$call->name);
            $args = argsOf($call,count($call->args));
            $params = $this->parameters($method,$args,$call);
            $body = array_values(array_filter($method->stmts,static fn($s)=>!$s instanceof T\Nop));
            if ((count($body)===3 && $body[1] instanceof T\While_) ||
                (count($body)===4 && $body[2] instanceof T\Do_)) {
                $output[] = $this->guardedWait($body,$classes,$field,$class,$params);
                continue;
            }
            if ((count($body)===4 && $body[1] instanceof T\While_) || (count($body)===3 && $body[1] instanceof T\Do_)) {
                $body = $this->polling($body,$classes,$field,$params);
            }
            $fluent = false;
            foreach ($body as $i=>$stmt) {
                $return = $stmt instanceof T\Return_;
                must($stmt instanceof T\Expression || ($return && $i===array_key_last($body)),$stmt,'complex page body');
                $x = $stmt->expr;
                if ($return && $x instanceof E\Variable && $x->name==='this') {
                    $fluent = true;
                    continue;
                }
                if (!$return && $x instanceof E\MethodCall && $x->name instanceof Identifier &&
                    (string)$x->name==='goto' && $x->var instanceof E\MethodCall) {
                    $output[] = $this->frontend($x,$classes,$field,$class,$params);
                    continue;
                }
                $steps = [];
                while ($x instanceof E\MethodCall && $x->name instanceof Identifier) {
                    $step = clone $x;
                    $step->args = [];
                    foreach (argsOf($x,count($x->args)) as $arg) {
                        $step->args[] = new PhpParser\Node\Arg($this->literal($arg,$class,$params));
                    }
                    array_unshift($steps,$step);
                    $x = $x->var;
                }
                must($steps,$stmt,'unsupported page statement');
                if ($x instanceof E\Variable && $x->name==='this') {
                    array_push($output,...$this->expand($object,$steps,$return,$depth+1,$class));
                    $fluent = $return;
                } else {
                    must(!$return && $x instanceof E\PropertyFetch && $x->var instanceof E\Variable &&
                        $x->var->name==='this' && $x->name instanceof Identifier &&
                        (string)$x->name===$field,$stmt,'unsupported page receiver');
                    array_push($output,...$steps);
                }
            }
            must($fluent || (!$assigned && $index===array_key_last($chain)),$call,'page method does not return this');
        }
        return $output;
    }
}
