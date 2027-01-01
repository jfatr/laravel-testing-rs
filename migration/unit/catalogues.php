<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier, ArrayItem};

// Index the keys of literal maps without instantiating the objects in them.
// Only sorted, zero-argument providers backed by those exact maps qualify.
trait UnitCatalogues
{
    private array $payloadProviders = [];

    // A named provider may compute fixture values but must declare its row
    // names and arities explicitly. Only accept simple assignments followed
    // by a single table. Validate both the source and result at execution.
    private function indexProvider(T\Class_ $class, T\ClassMethod $method,string $name,string $hash): void
    {
        if (!str_starts_with($name,'Tests\\Support\\Payloads\\') || !$class->isFinal() ||
            !$method->isStatic() || !$method->isPublic() || $method->params || $method->byRef ||
            $method->attrGroups || !$method->stmts || !$method->returnType instanceof Identifier ||
            (string)$method->returnType!=='array') return;
        $body = $method->stmts;
        $last = array_pop($body);
        if (!$last instanceof T\Return_ || !$last->expr instanceof E\Array_ || !$last->expr->items) return;
        foreach ($body as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable || !is_string($stmt->expr->var->name)) return;
        }
        $shape = [];
        foreach ($last->expr->items as $item) {
            if (!$item || !$item->key instanceof S\String_ || is_numeric($item->key->value) ||
                $item->byRef || $item->unpack || isset($shape[$item->key->value]) ||
                !$item->value instanceof E\Array_ || !$item->value->items) return;
            foreach ($item->value->items as $arg) if (!$arg || $arg->key || $arg->unpack || $arg->byRef) return;
            $shape[$item->key->value] = count($item->value->items);
        }
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($method->stmts,E::class) as $expr) {
            if ($expr instanceof E\StaticCall && $expr->class instanceof Name && (string)$expr->class==='self' &&
                $expr->name instanceof Identifier && ($callee=$class->getMethod((string)$expr->name)) &&
                $callee->isStatic() && $callee->returnType instanceof Identifier &&
                (string)$callee->returnType==='array' && count($callee->stmts ?? [])===1 &&
                $callee->stmts[0] instanceof T\Return_ && called($callee->stmts[0]->expr,['array_map']) &&
                !(new PhpParser\NodeFinder)->findFirst($callee,static fn($node)=>
                    ($node instanceof PhpParser\Node\Param && $node->byRef) ||
                    ($node instanceof E && !($node instanceof E\ArrowFunction || $node instanceof E\Variable ||
                        $node instanceof S\String_ || $node instanceof S\Int_ || $node instanceof S\InterpolatedString ||
                        called($node,['array_map','range'])))) &&
                ($callee->stmts[0]->expr->args[0]->value ?? null) instanceof E\ArrowFunction) continue;
            if (!($expr instanceof E\Array_ || $expr instanceof E\Assign || $expr instanceof E\Variable ||
                $expr instanceof E\ClassConstFetch || $expr instanceof E\ConstFetch ||
                $expr instanceof E\BinaryOp\Plus || $expr instanceof S\String_ || $expr instanceof S\Int_ ||
                $expr instanceof S\InterpolatedString)) return;
        }
        $this->payloadProviders[$name][(string)$method->name] = [$hash,$shape];
    }

    private array $sourceConstants = [];
    private array $literalLists = [];
    private array $arrayBuilders = [];
    private array $scalarBuilders = [];

    // Optional source directories are parsed only. Never autoload a provider
    // or evaluate arbitrary constants to discover the size of a dataset.
    private function indexLiterals(T\Class_ $class, string $name, string $hash): void
    {
        foreach ($class->getConstants() as $declaration) {
            if (!$declaration->isPublic()) continue;
            foreach ($declaration->consts as $constant) {
                if ($constant->value instanceof S\Int_ || $constant->value instanceof S\String_) {
                    $this->sourceConstants[$name][(string)$constant->name] = [$hash,$constant->value];
                }
            }
        }
        // Public lists built from the same class's public scalar constants.
        foreach ($class->getConstants() as $decl) {
            if (!$decl->isPublic()) continue;
            foreach ($decl->consts as $constant) {
                if (!$constant->value instanceof E\Array_ || !$constant->value->items) continue;
                $list=[];
                foreach ($constant->value->items as $item) {
                    if (!$item || $item->unpack || $item->key || $item->byRef) continue 2;
                    $value=$item->value;
                    if ($value instanceof E\ClassConstFetch && $value->class instanceof Name &&
                        (string)$value->class==='self' && $value->name instanceof Identifier)
                        $value=$this->sourceConstants[$name][(string)$value->name][1] ?? null;
                    if (!$value instanceof S\String_) continue 2;
                    $list[]=new PhpParser\Node\ArrayItem($value);
                }
                $this->sourceConstants[$name][(string)$constant->name]=[$hash,new E\Array_($list)];
            }
        }
        foreach ($class->getMethods() as $method) {
            $this->indexProvider($class,$method,$name,$hash);
            // Explicitly indexed generators run only through the application
            // binding. Discovery needs the signature, never an actual sample.
            if (str_starts_with($name,'App\\') && str_ends_with($name,'Generator') &&
                preg_match('/^valid[A-Z][A-Za-z0-9]*$/D',(string)$method->name) &&
                $method->isStatic() && $method->isPublic() && !$method->byRef && !$method->attrGroups &&
                !$method->params && $method->stmts && $method->returnType instanceof Identifier &&
                (string)$method->returnType==='string')
                $this->scalarBuilders[$name][(string)$method->name] = $hash;
            if (str_starts_with($name,'Database\\Factories\\') && $method->isStatic() && $method->isPublic() &&
                !$method->byRef && !$method->attrGroups && count($method->stmts ?? [])===1 &&
                $method->stmts[0] instanceof T\Return_ && $method->stmts[0]->expr instanceof E\Array_ &&
                $method->returnType instanceof Identifier && (string)$method->returnType==='array' &&
                !(new PhpParser\NodeFinder)->findFirst($method,static fn($node)=>
                    ($node instanceof PhpParser\Node\Param && $node->byRef) ||
                    ($node instanceof E && !($node instanceof E\Array_ || $node instanceof E\Variable ||
                        $node instanceof S\String_ || $node instanceof S\Int_ || $node instanceof S\Float_ ||
                        $node instanceof E\ConstFetch || $node instanceof E\ClassConstFetch || $node instanceof E\BinaryOp\Identical ||
                        (($node instanceof E\PropertyFetch || $node instanceof E\NullsafePropertyFetch) &&
                            $node->name instanceof Identifier && (string)$node->name==='value') ||
                        ($node instanceof E\StaticCall && $node->class instanceof Name &&
                            $node->name instanceof Identifier && (string)$node->name==='fromBool')))))
                $this->arrayBuilders[$name][(string)$method->name] = $hash;
            // Only indexed, single-return value builders. Their calls go
            // through the normal application binding after case setup.
            if (str_starts_with($name,'App\\') && $method->isStatic() && $method->isPublic() &&
                !$method->byRef && !$method->attrGroups && $method->returnType instanceof Identifier &&
                in_array((string)$method->returnType,['int','string','float'],true) &&
                count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                !(new PhpParser\NodeFinder)->findFirst($method,static fn($node)=>
                    ($node instanceof PhpParser\Node\Param && $node->byRef) ||
                    ($node instanceof E && !($node instanceof E\Variable || $node instanceof S\String_ ||
                        $node instanceof S\Int_ || $node instanceof S\Float_ || $node instanceof E\ClassConstFetch ||
                        $node instanceof E\Cast\Int_ || $node instanceof E\Cast\Double || $node instanceof E\BinaryOp\Mul ||
                        ($node instanceof E\PropertyFetch && $node->name instanceof Identifier && (string)$node->name==='value') ||
                        ($node instanceof E\StaticCall && $node->class instanceof Name && $node->name instanceof Identifier &&
                            preg_match('/(?:Helper|Consts)$/D',$node->class->getLast())) || called($node,['min','max']))))) {
                $this->scalarBuilders[$name][(string)$method->name] = $hash;
            }
            if ($method->isStatic() && $method->isPublic() && !$method->byRef && !$method->attrGroups &&
                count($method->stmts ?? [])===1 && $method->stmts[0] instanceof T\Return_ &&
                $method->returnType instanceof Identifier && (string)$method->returnType==='array' &&
                str_starts_with($name,'Tests\\Support\\Payloads\\') &&
                !(new PhpParser\NodeFinder)->findFirst($method,static fn($node)=>
                    ($node instanceof PhpParser\Node\Param && $node->byRef) ||
                    ($node instanceof E && !($node instanceof E\Array_ || $node instanceof E\Variable ||
                        $node instanceof S\String_ || $node instanceof S\Int_ || $node instanceof S\Float_ ||
                        $node instanceof E\ConstFetch || called($node,['array_merge','array_replace']))))) {
                $this->arrayBuilders[$name][(string)$method->name] = $hash;
            }
            if (!$method->isStatic() || !$method->isPublic() || $method->params || $method->byRef ||
                $method->attrGroups || count($method->stmts ?? [])!==1 ||
                !$method->returnType instanceof Identifier || (string)$method->returnType!=='array' ||
                !$method->stmts[0] instanceof T\Return_ || !$method->stmts[0]->expr instanceof E\Array_) continue;
            $rows = $method->stmts[0]->expr;
            foreach ($rows->items as $item) {
                if (!$item || $item->byRef || $item->unpack || $item->key ||
                    !($item->value instanceof S\Int_ || $item->value instanceof S\String_)) continue 2;
            }
            $this->literalLists[$name][(string)$method->name] = [$hash,$rows];
        }
    }

    private function indexedBuilder(E $expr, bool $arrayOnly = false): bool
    {
        if (!$expr instanceof E\StaticCall || !$expr->class instanceof Name ||
            $expr->class->isSpecialClassName() || !$expr->name instanceof Identifier) return false;
        $class = ltrim($this->name($expr->class,true),'\\');
        $hash = $this->arrayBuilders[$class][(string)$expr->name] ?? null;
        if (!$arrayOnly) {
            $hash ??= $this->scalarBuilders[$class][(string)$expr->name] ??
                ($this->literalLists[$class][(string)$expr->name][0] ?? null);
        }
        if (!$hash) return false;
        $this->sourceHashes[$class] = $hash;
        return true;
    }

    private function datasetScalar(E $value): E
    {
        // A seed range is frozen when the suite is generated.
        if (called($value,['max']) && count($value->args)===2) {
            [$minimum,$cast] = argsOf($value,2);
            if ($minimum instanceof S\Int_ && $minimum->value===1 && $cast instanceof E\Cast\Int_ &&
                called($cast->expr,['env']) && count($cast->expr->args)===2) {
                [$key,$default] = argsOf($cast->expr,2);
                if ($key instanceof S\String_ && preg_match('/^[A-Z][A-Z0-9_]*_SEEDS?$/D',$key->value) &&
                    $default instanceof S\Int_) {
                    $raw = getenv($key->value);
                    $this->lookups['env:'.$key->value] = $raw===false ? null : hash('sha256',$raw);
                    must($raw===false || preg_match('/^-?[0-9]{1,15}$/D',$raw),$value,'integer seed');
                    return new S\Int_(max(1,$raw===false ? $default->value : (int)$raw));
                }
            }
        }
        if ($value instanceof E\ClassConstFetch && $value->class instanceof Name &&
            !$value->class->isSpecialClassName() && $value->name instanceof Identifier) {
            $class = ltrim($this->name($value->class,true),'\\');
            if ($entry=$this->sourceConstants[$class][(string)$value->name] ?? null) {
                $this->sourceHashes[$class] = $entry[0];
                return $entry[1];
            }
        }
        if ($value instanceof E\BinaryOp\Plus || $value instanceof E\BinaryOp\Minus) {
            $a = $this->datasetScalar($value->left);
            $b = $this->datasetScalar($value->right);
            if ($a instanceof S\Int_ && $b instanceof S\Int_) {
                $n = $value instanceof E\BinaryOp\Plus ? $a->value+$b->value : $a->value-$b->value;
                if (is_int($n)) return new S\Int_($n,$value->getAttributes());
            }
        }
        return $value;
    }

    private array $catalogues = [];
    private array $fixtureLiterals = [];

    private function indexCatalogues(T\Class_ $class, string $name, string $hash): void
    {
        foreach ($class->getMethods() as $method) {
            if (!$method->isStatic() || !$method->isPublic() || $method->params || count($method->stmts ?? [])!==3) continue;
            [$start,$sort,$end] = $method->stmts;
            if (!$start instanceof T\Expression || !$start->expr instanceof E\Assign ||
                !$start->expr->var instanceof E\Variable || !$start->expr->expr instanceof E\Array_ ||
                !$sort instanceof T\Expression || !called($sort->expr,['sort']) || count($sort->expr->args)!==1 ||
                !$end instanceof T\Return_ || !$end->expr instanceof E\Variable ||
                !$sort->expr->args[0]->value instanceof E\Variable ||
                $start->expr->var->name!==$sort->expr->args[0]->value->name ||
                $start->expr->var->name!==$end->expr->name) continue;
            $keys = [];
            foreach ($start->expr->expr->items as $item) {
                if (!$item || !$item->unpack || !called($item->value,['array_keys']) ||
                    count($item->value->args)!==1) continue 2;
                $call = $item->value->args[0]->value;
                if (!$call instanceof E\StaticCall || !$call->class instanceof Name || (string)$call->class!=='self' ||
                    !$call->name instanceof Identifier || $call->args) continue 2;
                $map = $class->getMethod((string)$call->name);
                if (!$map || !$map->isStatic() || $map->params || count($map->stmts ?? [])!==1 ||
                    !$map->stmts[0] instanceof T\Return_ || !$map->stmts[0]->expr instanceof E\Array_) continue 2;
                $unique = [];
                foreach ($map->stmts[0]->expr->items as $entry) {
                    if (!$entry || !$entry->key instanceof S\String_ || is_numeric($entry->key->value)) continue 3;
                    $unique[$entry->key->value] = true;
                }
                array_push($keys,...array_keys($unique));
            }
            sort($keys);
            $this->catalogues[$name][(string)$method->name] = [$hash,$keys];
        }
    }

    private function catalogueRows(E $expr): ?E\Array_
    {
        if (!$expr instanceof E\StaticCall || !$expr->class instanceof Name ||
            !$expr->name instanceof Identifier || $expr->args) return null;
        $class = ltrim($this->name($expr->class,true),'\\');
        if ($provider = $this->payloadProviders[$class][(string)$expr->name] ?? null) {
            [$hash,$shape] = $provider;
            $this->sourceHashes[$class] = $hash;
            $items = [];
            foreach ($shape as $key=>$size) {
                $values = [];
                for ($i=0;$i<$size;++$i) {
                    $cell = clone $expr;
                    $cell->setAttribute('providerCell',[$class,(string)$expr->name,$hash,$key,$size,$i]);
                    $values[] = new ArrayItem($cell);
                }
                $items[] = new ArrayItem(new E\Array_($values),new S\String_($key));
            }
            return new E\Array_($items);
        }
        if ($list = $this->literalLists[$class][(string)$expr->name] ?? null) {
            $this->sourceHashes[$class] = $list[0];
            return $list[1];
        }
        $entry = $this->catalogues[$class][(string)$expr->name] ?? null;
        if (!$entry) return null;
        [$this->sourceHashes[$class],$keys] = $entry;
        return new E\Array_(array_map(static fn($key)=>new ArrayItem(new S\String_($key)),$keys));
    }

    // Test-only declarations are emitted in their original namespace, behind
    // a loader invoked at the point the test declares its fixture. Never
    // execute a PHP string at discovery or dispatch arbitrary code at runtime.
    private function fixtureDeclaration(E\Eval_ $call): void
    {
        global $parser,$pp;
        $source = $call->expr instanceof E\Variable ? ($this->fixtureLiterals[$this->variables[$call->expr->name] ?? ''] ?? null) : null;
        must(is_string($source),$call,'literal fixture declaration required');
        try {
            $tree = $parser->parse('<?php '.$source);
        } catch (PhpParser\Error) {
            throw new DomainException('invalid fixture declaration');
        }
        must(count($tree)===1 && $tree[0] instanceof T\Namespace_ && $tree[0]->name &&
            $tree[0]->name->getFirst()==='App' && $tree[0]->stmts,$call,'application fixture namespace');
        $namespace = (string)$tree[0]->name;
        foreach ($tree[0]->stmts as $class) {
            must(($class instanceof T\Class_ || $class instanceof T\Trait_ || $class instanceof T\Enum_) &&
                $class->name && !$class->attrGroups,$call,'fixture types only');
            foreach ($class->stmts as $member) {
                if ($member instanceof T\TraitUse && !$member->adaptations) continue;
                if ($member instanceof T\EnumCase && (!$member->expr || $this->literalValue($member->expr))) continue;
                if ($member instanceof T\Property) {
                    foreach ($member->props as $prop) must($prop->default && $this->literalValue($prop->default),$call,'literal fixture property');
                    continue;
                }
                must($member instanceof T\ClassMethod && !str_starts_with((string)$member->name,'__') &&
                    !$member->params && !$member->attrGroups && count($member->stmts ?? [])===1 &&
                    $member->stmts[0] instanceof T\Return_,$call,'simple fixture method');
                $value = $member->stmts[0]->expr;
                must($this->literalValue($value) || ($value instanceof E\Cast\String_ &&
                    $value->expr instanceof E\StaticCall && $value->expr->class instanceof Name\FullyQualified &&
                    (string)$value->expr->class==='Illuminate\\Support\\Str' && (string)$value->expr->name==='uuid' &&
                    !$value->expr->args),$call,'fixture method return');
            }
        }
        $id = 'declareFixture_'.hash('sha256',$source);
        $body = $pp->prettyPrint($tree[0]->stmts);
        $this->doubleLoaders[(int)$this->strict][$id] = "namespace $namespace { function $id(): void {\n$body\n} }";
        $this->invoke('\\'.$namespace.'\\'.$id.'()',[]);
    }
}
