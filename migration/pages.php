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

function browserPageInputs(): array
{
    $sources = browserPageSources();
    return [$sources ? new BrowserPages($sources) : null,array_keys($sources)];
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

    public function expand(array $object, array $chain, bool $assigned, int $depth=0): array
    {
        [$classes,$field] = $object;
        $output = [];
        foreach ($chain as $index=>$call) {
            must($depth<12 && $call instanceof E\MethodCall && $call->name instanceof Identifier,
                $call,'unsupported or recursive page method');
            $method = null;
            foreach ($classes as $class) {
                $method = $class->getMethod((string)$call->name);
                if ($method) break;
            }
            must($method && !$method->isStatic() && !$method->byRef && !$method->isAbstract() &&
                ($method->isPublic() || ($depth && $method->isProtected())) &&
                !str_starts_with((string)$method->name,'__'),$call,'unsupported page method '.$call->name);
            $args = argsOf($call,count($call->args));
            $params = $this->parameters($method,$args,$call);
            $body = array_values(array_filter($method->stmts,static fn($s)=>!$s instanceof T\Nop));
            $fluent = false;
            foreach ($body as $i=>$stmt) {
                $return = $stmt instanceof T\Return_;
                must($stmt instanceof T\Expression || ($return && $i===array_key_last($body)),$stmt,'complex page body');
                $x = $stmt->expr;
                if ($return && $x instanceof E\Variable && $x->name==='this') {
                    $fluent = true;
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
                    array_push($output,...$this->expand($object,$steps,$return,$depth+1));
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
