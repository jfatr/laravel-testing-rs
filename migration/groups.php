<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Identifier};

// Keep the original AST intact for inventory and lifecycle fingerprints.
function pestDeclarations(array $tree, array $parents = [], bool $capture = false, array $hooks = [], array $cleanup = []): array
{
    $result = $locals = [];
    if ($capture) {
        foreach ($tree as $statement) {
            if ($statement instanceof T\Expression && called($statement->expr,['beforeEach','afterEach'])) {
                [$hook] = argsOf($statement->expr,1);
                if ($hook instanceof E\ArrowFunction && !$hook->params && !$hook->byRef &&
                    !$hook->attrGroups && !$hook->returnType) {
                    $hook = new E\Closure(['stmts'=>[new T\Expression($hook->expr)]],$hook->getAttributes());
                }
                must($hook instanceof E\Closure && !$hook->params && !$hook->uses && !$hook->byRef
                    && !$hook->attrGroups && pestVoid($hook),$hook,'complex lifecycle hook');
                if (called($statement->expr,['beforeEach'])) $hooks[] = $hook->stmts;
                else {
                    must(!$cleanup,$hook,'multiple cleanup hooks');
                    $cleanup = [$hook->stmts];
                }
            }
        }
    }
    foreach ($tree as $statement) {
        if ($statement instanceof T\Use_ || $statement instanceof T\GroupUse) {
            // Imports can shadow a global Pest function or change a known hook.
            foreach ($statement->uses as $use) {
                if (($use->type ?: $statement->type) === T\Use_::TYPE_FUNCTION
                    && in_array(strtolower((string) $use->getAlias()), [
                        'test','it','expect','visit','describe','beforeeach','aftereach','getenv',
                    ], true)) {
                    throw new DomainException('Imported function shadows a Pest or lifecycle call');
                }
            }
            continue;
        }
        $expr = $statement instanceof T\Expression ? $statement->expr : null;
        if ($capture && called($expr,['beforeEach','afterEach'])) continue;
        if ($capture && $expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
            (string)$expr->name==='group' && called($expr->var,['describe'])) {
            foreach (argsOf($expr,count($expr->args)) as $group) lit($group);
            $expr = $expr->var;
        }
        if ($expr && called($expr, ['describe'])) {
            [$title, $closure] = argsOf($expr, 2);
            must($closure instanceof E\Closure && !$closure->params && !$closure->uses
                && !$closure->byRef && !$closure->attrGroups && pestVoid($closure),
                $expr, 'unsupported describe closure');
            array_push($result, ...pestDeclarations($closure->stmts, [...$parents, lit($title)], $capture, $hooks, $cleanup));
            continue;
        }
        if ($capture && $expr instanceof E\Assign && $expr->var instanceof E\Variable &&
            is_string($expr->var->name) && ($expr->expr instanceof E\ArrowFunction ||
                ($expr->expr instanceof E\Closure && !$expr->expr->uses) ||
                $expr->expr instanceof PhpParser\Node\Scalar\String_ ||
                $expr->expr instanceof PhpParser\Node\Scalar\Int_ ||
                $expr->expr instanceof PhpParser\Node\Scalar\Float_ ||
                ($expr->expr instanceof E\ClassConstFetch && $expr->expr->class instanceof PhpParser\Node\Name &&
                    $expr->expr->name instanceof Identifier))) {
            $locals[$expr->var->name] = $statement;
            continue;
        }
        if ($capture && $expr instanceof E\Assign && $expr->var instanceof E\Variable
            && is_string($expr->var->name) && $expr->expr instanceof E\Array_) {
            $dynamic = (new PhpParser\NodeFinder)->findFirst([$expr->expr], static fn($n) =>
                !($n instanceof E\Array_ || ($n instanceof PhpParser\Node\ArrayItem && !$n->unpack && !$n->byRef)
                    || $n instanceof PhpParser\Node\Scalar\String_ || $n instanceof PhpParser\Node\Scalar\Int_
                    || $n instanceof PhpParser\Node\Scalar\Float_ || $n instanceof PhpParser\Node\Name
                    || $n instanceof Identifier || $n instanceof E\ClassConstFetch || $n instanceof E\ConstFetch
                    || $n instanceof E\UnaryMinus));
            must(!$dynamic,$expr,'dynamic shared fixture');
            $locals[$expr->var->name] = $statement;
            continue;
        }
        // PHP functions declared while registering a describe group have file-wide names.
        if ($parents && !($capture && $statement instanceof T\Function_)) {
            $base = $expr;
            while ($base instanceof E\MethodCall) $base = $base->var;
            must(called($base, ['test','it']), $statement, 'scoped setup requires review');
        }
        $result[] = [$statement, $parents, $locals, $hooks, $cleanup];
    }
    return $result;
}

function pestVoid(E\Closure $closure): bool
{
    return !$closure->returnType || ($closure->returnType instanceof Identifier
        && strtolower((string) $closure->returnType) === 'void');
}
