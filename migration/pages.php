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

    private function literal(E $expr, T\Class_ $class, array $params): S\String_
    {
        if ($expr instanceof E\Variable && is_string($expr->name) && isset($params[$expr->name])) return $params[$expr->name];
        if ($expr instanceof E\BinaryOp\Concat) {
            return new S\String_($this->literal($expr->left,$class,$params)->value.
                $this->literal($expr->right,$class,$params)->value);
        }
        if ($expr instanceof E\ClassConstFetch && $expr->class instanceof Name &&
            (string)$expr->class==='self' && $expr->name instanceof Identifier) {
            foreach ($class->getConstants() as $group) foreach ($group->consts as $constant) {
                if ((string)$constant->name===(string)$expr->name) {
                    $expr = $constant->value;
                    break 2;
                }
            }
        }
        must($expr instanceof S\String_,$expr,'expected literal page argument');
        return $expr;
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
            must(count($args)<=count($method->params),$call,'extra page argument');
            $params = [];
            foreach ($method->params as $i=>$param) {
                $value = $args[$i] ?? $param->default;
                must(!$param->byRef && !$param->variadic && $value instanceof S\String_ &&
                    (!$param->type || ($param->type instanceof Identifier && (string)$param->type==='string')),
                    $call,'expected string page parameter');
                $params[$param->var->name] = $value;
            }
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
