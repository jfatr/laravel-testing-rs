<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier};

trait UnitInactive
{
    private bool $preserveInactive = false;

    // Recognize a shared local health check. Never include the source
    // closure or turn arbitrary socket expressions into network calls.
    private function localHealthHooks(array $tree): array
    {
        $health=<<<'PHP'
function (): bool {
    $connection = @fsockopen('127.0.0.1', 9000, $errno, $errstr, 1);
    if ($connection === false) {
        return true;
    }
    stream_set_timeout($connection, 2);
    @fwrite($connection, "GET /minio/health/live HTTP/1.0\r\nHost: 127.0.0.1:9000\r\n\r\n");
    $statusLine = @fgets($connection, 128);
    fclose($connection);
    return !is_string($statusLine) || !str_starts_with($statusLine, 'HTTP/');
}
PHP;
        $checks=[];
        foreach ($tree as $statement) {
            if (!$statement instanceof T\Expression) continue;
            $node=$statement->expr;
            if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) {
                unset($checks[$node->var->name]);
                if ($node->expr instanceof E\Closure && (new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($node->expr)===$health)
                    $checks[$node->var->name]=true;
                continue;
            }
            if (!$checks) continue;
            $probe=new E\FuncCall(new PhpParser\Node\Name('localHealthUnavailable'),[],['localHealth'=>true]);
            if ($node instanceof E\MethodCall && $node->name instanceof Identifier && (string)$node->name==='skip' &&
                ($arg=$node->args[0]->value ?? null) instanceof E\Variable && isset($checks[$arg->name])) {
                $node->args[0]->value=$probe;
            }
            if (called($node,['afterEach']) && ($hook=$node->args[0]->value ?? null) instanceof E\Closure &&
                count($hook->uses)===1 && !$hook->uses[0]->byRef && isset($checks[$name=$hook->uses[0]->var->name]) &&
                ($first=$hook->stmts[0] ?? null) instanceof T\If_ && !$first->else && !$first->elseifs &&
                count($first->stmts)===1 && $first->stmts[0] instanceof T\Return_ && !$first->stmts[0]->expr &&
                $first->cond instanceof E\FuncCall && !$first->cond->args && $first->cond->name instanceof E\Variable &&
                $first->cond->name->name===$name) {
                $hook->uses=[];
                $hook->stmts=[new T\If_(new E\BooleanNot($probe),['stmts'=>array_slice($hook->stmts,1)])];
            }
        }
        return $tree;
    }

    // Lower a simple conditional group to the same runtime predicate on
    // each direct child. Keep the original tree intact for the inventory.
    private function conditionalGroups(array $tree): array
    {
        if (!$this->preserveInactive) return $tree;
        $tree=$this->localHealthHooks($tree);
        foreach ($tree as $index=>$statement) {
            if (!$statement instanceof T\Expression) continue;
            $call = $statement->expr;
            if (!$call instanceof E\MethodCall || !$call->name instanceof Identifier ||
                (string)$call->name!=='skip' || !called($call->var,['describe']) ||
                !(($call->args[0]->value ?? null) instanceof E\ArrowFunction)) continue;
            $closure = $call->var->args[1]->value ?? null;
            if (!$closure instanceof E\Closure) continue;
            $body = clone $closure;
            foreach ($closure->stmts as $i=>$child) {
                if ($child instanceof T\Nop) continue;
                if (!$child instanceof T\Expression) continue 2;
                if (called($child->expr,['beforeEach','afterEach'])) continue;
                $base = $child->expr;
                while ($base instanceof E\MethodCall) $base = $base->var;
                if (!called($base,['it','test'])) continue 2;
                $predicate = clone $call;
                $predicate->var = $child->expr;
                $body->stmts[$i] = new T\Expression($predicate,$child->getAttributes());
            }
            $group = clone $call->var;
            $group->args[1] = clone $group->args[1];
            $group->args[1]->value = $body;
            $tree[$index] = new T\Expression($group,$statement->getAttributes());
        }
        return $tree;
    }

    private function skipCase(?E $message): void
    {
        $reason = $message ? $this->value($message) : 'text("Skipped by source")';
        $this->lines[] = 'skip_case('.$reason.')?;';
    }

    // Only unconditional registration markers or the first operation of
    // the first setup hook qualify. Never evaluate a predicate at discovery.
    private function inactiveReason(E $x, array $hooks, array $locals): ?array
    {
        if (called($x,['todo'])) return ['todo',''];
        while ($x instanceof E\MethodCall && $x->name instanceof Identifier) {
            $name = (string)$x->name;
            if (in_array($name,['skip','todo'],true)) {
                if (!$x->args) return [$name,''];
                $arg = $x->args[0];
                $value = count($x->args)===1 && $arg instanceof PhpParser\Node\Arg && !$arg->name && !$arg->unpack ? $arg->value : null;
                if ($value instanceof E\Variable && is_string($value->name)) {
                    $value=$locals[$value->name]->expr->expr ?? null;
                } elseif ($value instanceof E\ConstFetch && $value->name->isUnqualified()) {
                    $value=$this->constants[(string)$value->name] ?? null;
                }
                if ($value instanceof S\String_ || $value instanceof E\BinaryOp\Concat) {
                    try {
                        $message = $this->testTitle($value);
                        if ($message!=='') return [$name,$message];
                    } catch (DomainException) {
                        return null;
                    }
                }
            }
            if ($name!=='group') break;
            $x = $x->var;
        }
        $first = $hooks[0][0] ?? null;
        if (!$first instanceof T\Expression || !$first->expr instanceof E\MethodCall) return null;
        $method = $first->expr;
        if (!$method->name instanceof Identifier || (string)$method->name!=='markTestSkipped' ||
            !(($method->var instanceof E\Variable && $method->var->name==='this') ||
              (called($method->var,['test']) && !$method->var->args))) return null;
        if (!$method->args) return ['skip',''];
        if (count($method->args)===1 && ($method->args[0]->value ?? null) instanceof S\String_ &&
            !$method->args[0]->name && !$method->args[0]->unpack) return ['skip',$method->args[0]->value->value];
        return null;
    }

    private function inactiveRows(E $base, array $parents): array
    {
        $title = $this->testTitle($base->args[0]->value);
        if (called($base,['describe'])) {
            [, $body] = argsOf($base,2);
            must($body instanceof E\Closure,$base,'dynamic skipped group');
            $rows = [];
            foreach (pestDeclarations($body->stmts,[...$parents,$title],true) as [$stmt,$scope]) {
                must($stmt instanceof T\Expression,$base,'dynamic skipped group');
                $test = $stmt->expr;
                while ($test instanceof E\MethodCall) $test = $test->var;
                must(called($test,['it','test','todo']),$base,'dynamic skipped group');
                array_push($rows,...$this->inactiveRows($test,$scope));
            }
            return $rows;
        }
        if (called($base,['it'])) $title = 'it '.$title;
        // As Pest names it: source.php knows by it that PHP doesn't have to run this case.
        foreach (array_reverse($parents) as $parent) $title = "`$parent` → ".$title;
        return [['name'=>$title,'line'=>$base->getStartLine()]];
    }

    // What the review says of a declaration without Rust, for each of its tests: Pest's name, if it is
    // known here, and whether PHP always skips it.
    private function reviewRows(E $x, array $parents, array $hooks, array $locals, string $reason): array
    {
        // The rows of a dataset of groups have their own group, which this one name would leave out.
        $rows = $this->reviewTests($x,$x->getAttribute('groupRows') ? null : $parents,$hooks,$locals,false);
        return array_map(static fn($row)=>['line'=>$row['line'],'reason'=>$reason]+$row,$rows);
    }

    // $parents: null if a name of theirs is only known to PHP. $skipped: a group around this skips it.
    private function reviewTests(PhpParser\Node $node, ?array $parents, array $hooks, array $locals, bool $skipped): array
    {
        $mark = static fn($skipped)=>$skipped ? ['skipped'=>true] : [];
        $x = $node instanceof T\Expression ? $node->expr : $node;
        $marked = false;
        for ($base = $x; $base instanceof E\MethodCall || $base instanceof E\PropertyFetch; $base = $base->var) {
            $name = $base instanceof E\MethodCall && $base->name instanceof Identifier ? (string)$base->name : '';
            $marked = $marked || $name==='todo' || ($name==='skip' && !$base->args);
        }
        if (!called($base,['it','test','todo','arch','describe']) ||
            (called($base,['describe']) && !($base->args[1]->value ?? null) instanceof E\Closure)) {
            // Such as a loop that declares tests: only their lines are known.
            $found = new PestInventory;
            (new PhpParser\NodeTraverser($found))->traverse([$node]);
            return array_map(static fn($entry)=>['line'=>$entry['line']]+$mark($skipped),$found->declarations);
        }
        $skipped = $skipped || $marked || called($base,['todo']) || $this->inactiveReason($x,$hooks,$locals);
        $title = null;
        try {
            if ($parents!==null && isset($base->args[0]->value)) $title = $this->testTitle($base->args[0]->value);
        } catch (DomainException) {} // A name that only PHP knows.
        if (!called($base,['describe'])) {
            if (called($base,['it']) && $title!==null) $title = 'it '.$title;
            // Pest names a group with '`'.
            if ($title!==null) foreach (array_reverse($parents) as $parent) $title = "`$parent` → $title";
            return [['line'=>$base->getStartLine()]+($title===null ? [] : ['name'=>$title])+$mark($skipped)];
        }
        $statements = $base->args[1]->value->stmts;
        foreach ($hooks ? [] : $statements as $statement) {
            $hook = $statement instanceof T\Expression && called($statement->expr,['beforeEach']) ? $statement->expr->args[0]->value ?? null : null;
            if ($hook instanceof E\Closure || $hook instanceof E\ArrowFunction) {
                // A static one never runs: Pest fails with it.
                $hooks = [$hook->static ? [] : ($hook instanceof E\Closure ? $hook->stmts : [new T\Expression($hook->expr)])];
                break;
            }
        }
        $rows = [];
        // The group does not see the variables of the file: a reason in one of its own stays unknown.
        foreach ($statements as $statement)
            array_push($rows,...$this->reviewTests($statement,$title===null ? null : [...$parents,$title],$hooks,[],$skipped));
        return $rows;
    }

    private function preserveInactive(E $base,E $x,array $parents,array $hooks,array $locals,string $prefix,array &$report,array &$code): bool
    {
        if (!called($base,['it','test','todo','describe']) || !isset($base->args[0]->value) ||
            (!$this->preserveInactive && !$this->browser?->preserveInactive) ||
            !($reason = $this->inactiveReason($x,$hooks,$locals))) return false;
        try {
            $rows = $this->inactiveRows($base,$parents);
        } catch (DomainException) {
            return false;
        }
        [$kind,$message] = $reason;
        foreach ($rows as $row) {
            $id = 'inactive_'.$prefix.count($report['inactive'] ?? []);
            $report['inactive'][] = $row+['rust'=>$id,'kind'=>$kind,'reason'=>$message];
            $label = quoteRs(preg_replace('/[\x00-\x1f]/',' ',$kind.' '.$row['name'].' '.$message));
            $test = "#[test]\n#[ignore = $label]\nfn %s() -> Result<()> {\n".
                '    Err("Inactive source declaration. Regenerate after enabling it in PHP.".into())'."\n}";
            // The runner of the browser suites reads the backend at the end of the name of each test.
            $code[] = "#[cfg(test)]\n".($this->browser ? "mod $id {\nuse super::*;\n".sprintf($test,'php')."\n}" : sprintf($test,$id));
        }
        return true;
    }
}
