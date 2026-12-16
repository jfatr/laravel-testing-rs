<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Name, Identifier, ArrayItem};

// Index the keys of literal maps without instantiating the objects in them.
// Only sorted, zero-argument providers backed by those exact maps qualify.
trait UnitCatalogues
{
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
