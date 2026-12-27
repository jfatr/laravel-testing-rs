<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Identifier};

// Keep the original AST intact for inventory and lifecycle fingerprints.
function pestDeclarations(array $tree, array $parents = [], bool $capture = false, array $hooks = [], array $cleanup = [], ?callable $constant = null, array $locals = []): array
{
    $result = [];
    if ($capture) {
        $sharedFixtures=$fixtures=[];
        foreach ($tree as $statement) {
            if ($statement instanceof T\Expression && ($assign=$statement->expr) instanceof E\Assign &&
                $assign->var instanceof E\Variable && is_string($assign->var->name)) {
                unset($fixtures[$assign->var->name]);
                if ($constant && $constant($assign->expr)) $fixtures[$assign->var->name]=$statement;
            }
            if ($statement instanceof T\Expression && called($statement->expr,['beforeEach','afterEach'])) {
                [$hook] = argsOf($statement->expr,1);
                if ($hook instanceof E\ArrowFunction && !$hook->params && !$hook->byRef &&
                    !$hook->attrGroups && !$hook->returnType) {
                    $hook = new E\Closure(['static'=>$hook->static,'stmts'=>[new T\Expression($hook->expr)]],$hook->getAttributes());
                }
                if ($hook instanceof E\Closure && $hook->uses && called($statement->expr,['afterEach'])) {
                    must($hook->stmts,$hook,'empty cleanup');
                    foreach ($hook->uses as $use) {
                        $key=$use->var->name;
                        $initial=$fixtures[$key]->expr->expr ?? null;
                        must($use->byRef && $initial instanceof E\Array_ && !$initial->items,$use,'shared cleanup array');
                        $sharedFixtures[$key]=true;
                    }
                    $hook=clone $hook;
                    $hook->uses=[];
                    $hook->stmts[0]=clone $hook->stmts[0];
                    $hook->stmts[0]->setAttribute('sharedFixtures',$sharedFixtures);
                }
                if ($hook instanceof E\Closure && $hook->uses && called($statement->expr,['beforeEach'])) {
                    $init=[];
                    foreach ($hook->uses as $use) {
                        must(!$use->byRef && isset($fixtures[$use->var->name]),$use,'fixture hook capture');
                        $init[]=$fixtures[$use->var->name];
                    }
                    $hook=clone $hook;
                    $hook->uses=[];
                    $hook->stmts=[...$init,...$hook->stmts];
                }
                if ($hook instanceof E\ArrowFunction && !$hook->params && !$hook->byRef && !$hook->static &&
                    !$hook->attrGroups && $hook->expr instanceof E\Assign && $hook->expr->var instanceof E\PropertyFetch &&
                    $hook->expr->var->var instanceof E\Variable && $hook->expr->var->var->name==='this' &&
                    $hook->expr->expr instanceof PhpParser\Node\Scalar\String_ &&
                    (!$hook->returnType || (string)$hook->returnType==='string')) {
                    $hook=new E\Closure(['stmts'=>[new T\Expression($hook->expr)]],$hook->getAttributes());
                }
                // A static one cannot have $this, and Pest fails when it binds it.
                must($hook instanceof E\Closure && !$hook->static && !$hook->params && !$hook->uses && !$hook->byRef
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
        if ($capture && $statement instanceof T\Nop) continue;
        $expr = $statement instanceof T\Expression ? $statement->expr : null;
        if ($capture && called($expr,['beforeEach','afterEach'])) continue;
        if ($capture && $expr instanceof E\MethodCall && $expr->name instanceof Identifier &&
            (string)$expr->name==='group' && called($expr->var,['describe'])) {
            foreach (argsOf($expr,count($expr->args)) as $group) lit($group);
            $expr = $expr->var;
        }
        if ($expr && called($expr, ['describe'])) {
            [$title, $closure] = argsOf($expr, 2);
            must($closure instanceof E\Closure && !$closure->params && ($capture || !$closure->uses)
                && !$closure->byRef && !$closure->attrGroups && pestVoid($closure),
                $expr, 'unsupported describe closure');
            $scope = [];
            foreach ($closure->uses as $use) {
                $name = $use->var->name;
                must(!$use->byRef && isset($locals[$name]),$use,'unknown or reference describe capture');
                $scope[$name] = $locals[$name];
            }
            array_push($result, ...pestDeclarations($closure->stmts, [...$parents, lit($title)], $capture, $hooks, $cleanup, $constant, $scope));
            continue;
        }
        if ($capture && $expr instanceof E\Assign && $expr->var instanceof E\Variable &&
            is_string($expr->var->name) && ($expr->expr instanceof E\ArrowFunction ||
                ($expr->expr instanceof E\Closure && !array_filter($expr->expr->uses,
                    static fn($use)=>($use->byRef && !isset($sharedFixtures[$use->var->name])) || !isset($locals[$use->var->name]))) ||
                ($constant && $constant($expr->expr)))) {
            // Arrow functions capture the current callee by value, even if a
            // later declaration reuses its name before the test is registered.
            $fn=$expr->expr;
            if ($fn instanceof E\ArrowFunction && $fn->static && $fn->expr instanceof E\FuncCall &&
                $fn->expr->name instanceof E\Variable && is_string($fn->expr->name->name) &&
                isset($locals[$fn->expr->name->name])) {
                $statement=clone $statement;
                $statement->setAttribute('capturedCallee',$locals[$fn->expr->name->name]->expr->expr);
            }
            $locals[$expr->var->name] = $statement;
            continue;
        }
        if ($capture && $statement instanceof T\Foreach_ && !$statement->byRef &&
            $statement->expr instanceof E\Array_ && (!$statement->keyVar ||
            ($statement->keyVar instanceof E\Variable && is_string($statement->keyVar->name))) &&
            $statement->valueVar instanceof E\Variable &&
            is_string($statement->valueVar->name) && count($statement->stmts)===1 &&
            $statement->stmts[0] instanceof T\Expression && called($statement->stmts[0]->expr,['it','test'])) {
            // Keep a single declaration. Expansion is transactional in the
            // unit compiler so one unsupported row rejects the entire loop.
            $item = clone $statement->stmts[0];
            $item->expr = clone $item->expr;
            $item->expr->setAttribute('registrationLoop',$statement);
            $result[] = [$item, $parents, $locals, $hooks, $cleanup];
            if ($statement->keyVar) unset($locals[$statement->keyVar->name]);
            unset($locals[$statement->valueVar->name]);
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
