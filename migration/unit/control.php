<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier};

trait UnitControl
{
    private array $activeArraySlots = [];
    private array $appendedSlots = [];

    // Build an expression block so PHP calls in unselected arms never run.
    private function block($expr): string
    {
        $offset = count($this->lines);
        $value = $this->value($expr);
        $body = array_splice($this->lines,$offset);
        return "{\n".implode("\n",$body)."\n".$value."\n}";
    }

    // Split at the first nullsafe receiver. All later calls, including their
    // arguments and array offsets, belong inside the non-null branch.
    private function nullableChain($expr): ?string
    {
        $path = [];
        for ($node=$expr; $node instanceof E\MethodCall || $node instanceof E\PropertyFetch ||
            $node instanceof E\NullsafeMethodCall || $node instanceof E\NullsafePropertyFetch ||
            $node instanceof E\ArrayDimFetch; $node=$node->var) {
            $path[] = $node;
            if ($node instanceof E\NullsafeMethodCall || $node instanceof E\NullsafePropertyFetch) {
                $split = count($path)-1;
            }
        }
        if (!isset($split)) return null;
        $first = $path[$split];
        $value = $this->value($first->var);
        $id = count($this->lines);
        $receiver = new E\Variable('receiver',['rustReceiver'=>"_receiver_$id"]);
        $tail = $first instanceof E\NullsafeMethodCall
            ? new E\MethodCall($receiver,$first->name,$first->args,$first->getAttributes())
            : new E\PropertyFetch($receiver,$first->name,$first->getAttributes());
        for ($i=$split-1;$i>=0;--$i) {
            $parent = clone $path[$i];
            $parent->var = $tail;
            $tail = $parent;
        }
        $this->lines[] = "let _optional_$id = match $value { Null => Null, _receiver_$id => {";
        $result = $this->value($tail);
        $this->lines[] = $result.' } };';
        return "_optional_$id";
    }

    private function commandCheck($expr, bool $returnCode = false): ?string
    {
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier) return null;
        $method = (string)$expr->name;
        $outputOnly = in_array($method,['expectsOutput','expectsOutputToContain','doesntExpectOutput','doesntExpectOutputToContain'],true);
        if (!$outputOnly && !in_array($method,['assertOk','assertSuccessful','assertFailed','assertExitCode','assertNotExitCode'],true)) return null;
        $base = $outputOnly ? $expr : $expr->var;
        $outputs = [];
        while ($base instanceof E\MethodCall && $base->name instanceof Identifier &&
            in_array((string)$base->name,['expectsOutput','expectsOutputToContain','doesntExpectOutput','doesntExpectOutputToContain',
                'expectsConfirmation','expectsQuestion','expectsChoice','expectsTable','expectsSearch'],true)) {
            array_unshift($outputs,$base);
            $base = $base->var;
        }
        $direct = $base instanceof E\MethodCall && $base->name instanceof Identifier && in_array((string)$base->name,['artisan','mockArtisan'],true) &&
            (($base->var instanceof E\Variable && $base->var->name==='this') || (called($base->var,['test']) && !$base->var->args));
        // Status helpers are ambiguous on HTTP responses. The adapter checks PendingCommand at runtime.
        if (!$direct && !$outputs && !$returnCode && !in_array($method,['assertExitCode','assertNotExitCode'],true)) return null;
        $pending = $this->invoke('pendingCommand($args[0])',[$this->value($base)]);
        foreach ($outputs as $output) {
            must(!$output->isFirstClassCallable(),$output,'command expectation callable');
            $pending = $this->call('$args[0]->'.$output->name,$output,[$pending]);
        }
        if ($outputOnly) {
            // Laravel normally runs the command when the pending object is dropped.
            $exit = $this->invoke('$args[0]->run()',[$pending.'.clone()']);
            $this->recordCheck(count($outputs));
            return $returnCode ? $exit : $pending;
        }
        $code = 'Int(0)';
        if (in_array($method,['assertExitCode','assertNotExitCode'],true)) {
            [$expected] = argsOf($expr,1);
            must($expected instanceof PhpParser\Node\Scalar\Int_ || $expected instanceof E\ClassConstFetch,$expected,'command exit code');
            $code = $this->value($expected);
        } else argsOf($expr,0);
        $actual = $this->invoke('$args[0]->run()',[$pending.'.clone()']);
        $assert = in_array($method,['assertFailed','assertNotExitCode'],true) ? 'assert_ne!' : 'assert_eq!';
        $this->lines[] = $assert.'('.$actual.', '.$code.', "'.$method.' at PHP line '.$expr->getStartLine().'");';
        $this->recordCheck();
        return $returnCode ? $actual : $pending;
    }

    // A match used for side effects can reassign outer locals. Join the
    // selected arm's values exactly as for if/elseif, with one subject read.
    private function matchStatement(E\Match_ $expr, $owner): void
    {
        $subject = $this->value($expr->cond);
        $local = '_matched_'.count($this->lines);
        $this->lines[] = "let $local = $subject;";
        $receiver = new E\Variable('subject',['rustReceiver'=>$local.'.clone()']);
        $branch = $default = null;
        foreach ($expr->arms as $arm) {
            $body = $arm->body instanceof E\ConstFetch && strtolower((string)$arm->body->name)==='null'
                ? [] : [new T\Expression($arm->body)];
            if ($arm->conds===null) {
                must(!$default,$arm,'multiple defaults');
                $default = new T\Else_($body);
                continue;
            }
            $condition = null;
            foreach ($arm->conds as $key) {
                $equal = new E\BinaryOp\Identical($receiver,$key);
                $condition = $condition ? new E\BinaryOp\BooleanOr($condition,$equal) : $equal;
            }
            if (!$branch) $branch = new T\If_($condition,['stmts'=>$body]);
            else $branch->elseifs[] = new T\ElseIf_($condition,$body);
        }
        must($branch && $default,$expr,'assigning match needs a default');
        $branch->else = $default;
        $this->branch($branch,$owner);
    }

    private function matchArm(E $body, bool $discard): string
    {
        $base = $body;
        while ($base instanceof E\MethodCall || $base instanceof E\PropertyFetch) $base = $base->var;
        if (!$discard || !called($base,['expect'])) return $this->block($body);
        $offset = count($this->lines);
        $this->statement(new T\Expression($body));
        return "{\n".implode("\n",array_splice($this->lines,$offset))."\nNull\n}";
    }

    private function selection(E\Match_ $expr,bool $discard=false): string
    {
        $var = '_subject_'.count($this->lines);
        $subject = $this->value($expr->cond);
        $this->lines[] = "let $var = $subject;";
        $arms = [];
        $fallback = null;
        foreach ($expr->arms as $arm) {
            if ($arm->conds === null) {
                must($fallback === null,$arm,'multiple defaults');
                $fallback = $arm->body;
                continue;
            }
            $tests = [];
            foreach ($arm->conds as $cond) $tests[] = $var.' == '.$this->block($cond);
            $arms[] = 'if '.implode(' || ',$tests).' '.$this->matchArm($arm->body,$discard);
        }
        must($arms,$expr,'match requires a conditional arm');
        $arms[] = $fallback ? $this->matchArm($fallback,$discard) : '{ return Err("unhandled match expression".into()); }';
        $name = '_match_'.count($this->lines);
        $this->lines[] = "let $name = ".implode(' else ',$arms).';';
        return $name;
    }

    private function branch(T\If_ $stmt, $owner): void
    {
        if ($owner && $stmt->elseifs && !$stmt->else) {
            $last = $stmt->elseifs[array_key_last($stmt->elseifs)];
            if ($last->stmts && $last->stmts[array_key_last($last->stmts)] instanceof T\Return_) {
                $stmt = clone $stmt;
                array_pop($stmt->elseifs);
                $guard = new T\If_($last->cond,['stmts'=>$last->stmts],$last->getAttributes());
                $stmt->else = new T\Else_([$guard]);
            }
        }
        $saved = $this->variables;
        $start = count($this->lines);
        $ends = [];
        foreach ([$stmt,...$stmt->elseifs,$stmt->else] as $i=>$branch) {
            $head = $i ? 'else ' : '';
            if ($branch && !$branch instanceof T\Else_) $head .= 'if ('.$this->block($branch->cond).').truthy() ';
            $this->lines[] = $head.'{';
            foreach ($branch->stmts ?? [] as $inner) $this->statement($inner,$owner);
            $ends[count($this->lines)] = $this->variables;
            $this->lines[] = '}';
            $this->variables = $saved;
        }
        // Only export locals defined on every path, including an implicit else.
        $this->variables = array_intersect_key(...array_values($ends));
        $outputs = [];
        foreach ($this->variables as $name=>$value) {
            if (isset($this->references[$name]) && $value === $this->references[$name]) continue;
            foreach ($ends as $scope) {
                if (($saved[$name] ?? null) !== $scope[$name]) {
                    $outputs[$name] = '_join_'.$start.'_'.count($outputs);
                    break;
                }
            }
        }
        if (!$outputs) {
            if (!$stmt->else) array_splice($this->lines,-2);
            return;
        }
        $this->lines[$start] = 'let ('.implode(',',$outputs).',) = '.$this->lines[$start];
        foreach ($ends as $line=>$scope) {
            $values = [];
            foreach ($outputs as $name=>$local) $values[] = $scope[$name].'.clone()';
            $this->lines[$line] = '('.implode(',',$values).',) }';
        }
        $this->lines[count($this->lines)-1] .= ';';
        $this->variables = $outputs + $this->variables;
    }

    // Only locals initialized before the loop have a value on the zero-trip path.
    private function loopBody(array $body, array $outer, array $targets, int $start, $owner, ?string $counter = null, T\While_|T\For_|T\Do_|null $dynamic = null): void
    {
        if ($dynamic instanceof T\Do_) $this->retainLoopAssignments($body,$outer,$targets);
        $saved = $this->variables;
        $slots = [];
        foreach ($outer as $name=>$input) {
            if ($name === $counter || (isset($saved[$name]) && !isset($targets[$name]))) continue;
            $slot = '_state_'.$start.'_'.count($slots);
            $slots[$name] = $slot;
            if (!isset($targets[$name])) $this->variables[$name] = $slot;
        }
        if ($dynamic && !$dynamic instanceof T\Do_) {
            $condition = $this->value($dynamic instanceof T\While_ ? $dynamic->cond : $dynamic->cond[0]);
            $this->lines[] = 'if !('.$condition.').truthy() { break; }';
        }
        // A single keyed write can update the loop's private state in place.
        // PHP still normalizes the key. Never send the growing array back.
        $write = count($body)===1 && $body[0] instanceof T\Expression ? $body[0]->expr : null;
        $target = $write instanceof E\Assign ? $write->var : null;
        $keyed = $target instanceof E\ArrayDimFetch && $target->dim && $target->var instanceof E\Variable
            && is_string($target->var->name) ? $target->var->name : null;
        if ($keyed !== null && isset($slots[$keyed]) && !isset($targets[$keyed]) &&
            !$dynamic && !$counter && !$this->references) {
            $key = $this->value($target->dim);
            $value = $this->value($write->expr);
            must($this->variables[$keyed]===$slots[$keyed],$target,'array reassigned during loop write');
            $normalized = $this->invoke('array_key_first([$args[0]=>true])',[$key]);
            $this->lines[] = $slots[$keyed].'.put('.$normalized.', '.$value.')?;';
        } else {
            $keyed = null;
            $outerSlots = $this->activeArraySlots;
            $outerAppends = $this->appendedSlots;
            $this->activeArraySlots = array_diff_key($slots,$targets);
            $this->appendedSlots = [];
            try {
                $stop = $this->loopStatements($body,$owner);
                $appended = $this->appendedSlots;
            } finally {
                $this->activeArraySlots = $outerSlots;
                $this->appendedSlots = $outerAppends;
            }
        }
        if ($dynamic instanceof T\Do_) {
            $tail = $this->value($dynamic->cond);
            $this->lines[] = "let _again_$start = ($tail).truthy();";
        }
        if ($dynamic instanceof T\For_) {
            $step = new T\Expression($dynamic->loop[0]);
            if (isset($stop)) {
                $guard = '@step_'.$start;
                $local = '_step_'.$start;
                $this->lines[] = "let $local = Bool(!($stop).truthy());";
                $this->variables[$guard] = $local;
                $this->branch(new T\If_(new E\Variable($guard),['stmts'=>[$step]]),$owner);
                unset($this->variables[$guard]);
            } else $this->statement($step,$owner);
        }
        if ($counter !== null && ($this->variables[$counter] ?? null) !== $saved[$counter]) {
            throw new DomainException('modified loop counter');
        }
        foreach ($slots as $name=>$slot) {
            if (!isset($this->variables[$name])) throw new DomainException('undefined loop state '.$name);
            $value = $this->variables[$name];
            $mut = $value === $slot && $name !== $keyed && !isset($appended[$slot]) ? '' : 'mut ';
            $this->lines[$start] = "let $mut$slot = ".$outer[$name].".clone();\n".$this->lines[$start];
            if ($value !== $slot) $this->lines[] = "$slot = $value.clone();";
        }
        if (isset($stop)) $this->lines[] = 'if ('.$stop.').truthy() { break; }';
        if ($dynamic instanceof T\Do_) $this->lines[] = "if !_again_$start { break; }";
        $this->variables = $slots + array_diff_key($saved,$targets);
    }

    private function continueTail(array $body,E\Variable $flag): array
    {
        $tail = [];
        foreach (array_reverse($body) as $stmt) {
            if ($stmt instanceof T\If_ && !$stmt->elseifs && !$stmt->else && $stmt->stmts) {
                $prefix = $stmt->stmts;
                $end = array_pop($prefix);
                if ($end instanceof T\Continue_ && !$end->num) {
                    $prefix[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                    $tail = [new T\If_($stmt->cond,['stmts'=>$prefix,'else'=>new T\Else_(array_reverse($tail))])];
                    continue;
                }
            }
            $tail[] = $stmt;
        }
        return array_reverse($tail);
    }

    // A continue 2 in a direct inner foreach guard is a break followed
    // by a continue in the enclosing loop. Use an internal local so both
    // loops finish their state updates, even when the inner loop is empty.
    private function nestedGuards(array $body): array
    {
        $expanded = [];
        foreach ($body as $i=>$loop) {
            // Publish the outer block's writes before exiting on a nested break.
            if ($loop instanceof T\If_ && !$loop->elseifs && !$loop->else && $loop->stmts &&
                ($guard=$loop->stmts[array_key_last($loop->stmts)]) instanceof T\If_ &&
                !$guard->elseifs && !$guard->else && $guard->stmts &&
                ($jump=$guard->stmts[array_key_last($guard->stmts)]) instanceof T\Break_ && !$jump->num) {
                $stop=new E\Variable('@nested_break_'.count($this->lines).'_'.$i);
                $expanded[]=new T\Expression(new E\Assign($stop,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                $outer=clone $loop;
                $inner=clone $guard;
                $inner->stmts[array_key_last($inner->stmts)]=new T\Expression(new E\Assign($stop,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                $outer->stmts[array_key_last($outer->stmts)]=$inner;
                $expanded[]=$outer;
                $expanded[]=new T\If_($stop,['stmts'=>[$jump]]);
                continue;
            }
            // A chain of terminal guards can share a single continue flag.
            $cursor=$loop;
            $guards=[];
            while ($cursor instanceof T\If_ && !$cursor->elseifs && !$cursor->else && $cursor->stmts) {
                $guards[]=$cursor;
                $cursor=$cursor->stmts[array_key_last($cursor->stmts)];
            }
            if (count($guards)>2 && $cursor instanceof T\Continue_ && !$cursor->num) {
                $skip=new E\Variable('@skip_tail_'.count($this->lines).'_'.$i);
                $expanded[]=new T\Expression(new E\Assign($skip,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                $end=new T\Expression(new E\Assign($skip,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                foreach (array_reverse($guards) as $guard) {
                    $copy=clone $guard;
                    $copy->stmts[array_key_last($copy->stmts)]=$end;
                    $end=$copy;
                }
                $expanded[]=$end;
                $expanded[]=new T\If_($skip,['stmts'=>[$cursor]]);
                continue;
            }
            $flag = null;
            if ($loop instanceof T\TryCatch && !$loop->finally && count($loop->catches)===1) {
                $catch = $loop->catches[0];
                $exit = $loop->stmts[array_key_last($loop->stmts)] ?? null;
                $last=$catch->stmts[array_key_last($catch->stmts)] ?? null;
                $retry=$last instanceof T\Continue_ && !$last->num;
                if (($exit instanceof T\Break_ && !$exit->num && !$retry) ||
                    ($retry && count($loop->stmts)===1 && $exit instanceof T\Expression &&
                        $exit->expr instanceof E\Assign && ($exit->expr->var instanceof E\Variable || $exit->expr->var instanceof E\List_)) ||
                    ($retry && count($loop->stmts)===1 && $exit instanceof T\If_ && $exit->else && !$exit->elseifs)) {
                    $loop = clone $loop;
                    $jump = new E\Variable('@attempt_'.count($this->lines).'_'.$i);
                    $loop->setAttribute('loopResult',$jump->name);
                    if ($retry) {
                        $loop->catches[0] = clone $catch;
                        array_pop($loop->catches[0]->stmts);
                        $loop->setAttribute('retryOnError',true);
                    } else array_pop($loop->stmts);
                    $expanded[] = $loop;
                    $expanded[] = new T\If_($jump,['stmts'=>[$retry ? new T\Continue_() : new T\Break_()]]);
                    continue;
                }
            }
            if ($loop instanceof T\If_ && !$loop->elseifs && !$loop->else) {
                foreach ($loop->stmts as $j=>$guard) {
                    if (!$guard instanceof T\If_ || $guard->elseifs || $guard->else || !$guard->stmts) continue;
                    $prefix = $guard->stmts;
                    $jump = array_pop($prefix);
                    if (!$jump instanceof T\Continue_ || $jump->num) continue;
                    $loop = clone $loop;
                    $flag = new E\Variable('@skip_'.count($this->lines).'_'.$i);
                    $expanded[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                    $prefix[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                    $rest = array_slice($loop->stmts,$j+1);
                    $exit = $rest[array_key_last($rest)] ?? null;
                    if ($exit instanceof T\Continue_ && !$exit->num) {
                        array_pop($rest);
                        $rest[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                    }
                    $loop->stmts = array_slice($loop->stmts,0,$j);
                    $loop->stmts[] = new T\If_($guard->cond,['stmts'=>$prefix,'else'=>new T\Else_($this->continueTail($rest,$flag))]);
                    break;
                }
            }
            if ($loop instanceof T\If_ && $loop->elseifs && !$loop->else) {
                $k = array_key_last($loop->elseifs);
                $last = $loop->elseifs[$k];
                $guard = $last->stmts[array_key_last($last->stmts)] ?? null;
                if ($guard instanceof T\If_ && !$guard->else && !$guard->elseifs && $guard->stmts) {
                    $exit = $guard->stmts[array_key_last($guard->stmts)];
                    if ($exit instanceof T\Break_ && !$exit->num) {
                        $loop = clone $loop;
                        $last = $loop->elseifs[$k] = clone $last;
                        $guard = $last->stmts[array_key_last($last->stmts)] = clone $guard;
                        $flag = new E\Variable('@exit_'.count($this->lines).'_'.$i);
                        $expanded[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                        array_pop($guard->stmts);
                        $guard->stmts[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                        $expanded[] = $loop;
                        $expanded[] = new T\If_($flag,['stmts'=>[$exit]]);
                        continue;
                    }
                }
                $end = $last->stmts[array_key_last($last->stmts)] ?? null;
                if ($end instanceof T\Continue_ && !$end->num) {
                    $loop = clone $loop;
                    $last = $loop->elseifs[$k] = clone $last;
                    $flag = new E\Variable('@skip_'.count($this->lines).'_'.$i);
                    $expanded[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                    array_pop($last->stmts);
                    $last->stmts[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                }
            }
            if ($loop instanceof T\Foreach_) {
                foreach ($loop->stmts as $j=>$guard) {
                    if (!$guard instanceof T\If_ || $guard->elseifs || $guard->else || !$guard->stmts) continue;
                    $prefix = $guard->stmts;
                    $jump = array_pop($prefix);
                    if (!$jump instanceof T\Continue_ || !$jump->num instanceof PhpParser\Node\Scalar\Int_ ||
                        $jump->num->value!==2) continue;
                    if (!$flag) {
                        $loop = clone $loop;
                        $flag = new E\Variable('@skip_'.count($this->lines).'_'.$i);
                        $expanded[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('false'))));
                    }
                    $prefix[] = new T\Expression(new E\Assign($flag,new E\ConstFetch(new PhpParser\Node\Name('true'))));
                    $prefix[] = new T\Break_();
                    $loop->stmts[$j] = new T\If_($guard->cond,['stmts'=>$prefix]);
                }
            }
            $expanded[] = $loop;
            if ($flag) $expanded[] = new T\If_($flag,['stmts'=>[new T\Continue_()]]);
        }
        return $expanded;
    }

    // A terminal break still has to publish the iteration's writes.
    private function loopStatements(array $body, $owner): ?string
    {
        // Fold a guard around the rest of the iteration. A guarded break
        // must commit writes to the outer state before exiting the loop.
        $body = $this->functionBody($body);
        $last = end($body);
        $terminal = $last instanceof T\Break_ && !$last->num;
        $tail = [];
        $flag = null;
        if ($terminal) {
            array_pop($body);
            if ((new PhpParser\NodeFinder)->findFirstInstanceOf($body,T\Continue_::class)) {
                // A continue must skip the terminal break along with the rest of the tail.
                $terminal = false;
                $flag = '@stop_'.count($this->lines);
                $tail[] = new T\Expression(new E\Assign(new E\Variable($flag),
                    new E\ConstFetch(new PhpParser\Node\Name('true'))));
            }
        }
        // A following ternary may use a branch-local variable under the
        // complementary null check. Keep its evaluation in that same branch.
        for ($i=1;$i<count($body);++$i) {
            $if = $body[$i-1];
            $next = $body[$i];
            if (!$if instanceof T\If_ || !$if->else || $if->elseifs ||
                !$if->cond instanceof E\BinaryOp\Identical || !$if->cond->left instanceof E\Variable ||
                !is_string($key=$if->cond->left->name) || !$if->cond->right instanceof E\ConstFetch ||
                (string)$if->cond->right->name!=='null' || !$next instanceof T\Expression ||
                !($set=$next->expr) instanceof E\Assign || !$set->var instanceof E\Variable ||
                !($choice=$set->expr) instanceof E\Ternary || !$choice->cond instanceof E\BinaryOp\BooleanAnd ||
                !($guard=$choice->cond->left) instanceof E\BinaryOp\NotIdentical ||
                !$guard->left instanceof E\Variable || $guard->left->name!==$key ||
                !$guard->right instanceof E\ConstFetch || (string)$guard->right->name!=='null') continue;
            $writes = [...$if->stmts,...$if->else->stmts];
            foreach ($writes as $s) {
                if (!$s instanceof T\Expression || !$s->expr instanceof E\Assign ||
                    !$s->expr->var instanceof E\Variable || $s->expr->var->name===$key ||
                    (new PhpParser\NodeFinder)->findFirst([$s->expr->expr],static fn($n)=>
                        $n instanceof E\Assign || $n instanceof E\AssignOp || $n instanceof E\AssignRef)) continue 2;
            }
            if (isset($this->references[$key])) continue;
            $copy = clone $if;
            $copy->else = clone $if->else;
            $copy->stmts[] = new T\Expression(new E\Assign($set->var,$choice->else));
            $copy->else->stmts[] = $next;
            array_splice($body,$i-1,2,[$copy]);
        }
        foreach (array_reverse($this->nestedGuards($body)) as $inner) {
            if ($inner instanceof T\If_ && !$inner->elseifs && !$inner->else && $inner->stmts) {
                $prefix = $this->functionBody($inner->stmts);
                $jump = array_pop($prefix);
                if ($jump instanceof T\Continue_ && !$jump->num && !$prefix) {
                    $tail = [new T\If_(new E\BooleanNot($inner->cond),['stmts'=>array_reverse($tail)])];
                    continue;
                }
                $break = $jump instanceof T\Break_ && !$jump->num;
                if ($break || ($jump instanceof T\Continue_ && !$jump->num)) {
                    if ($break) {
                        $flag ??= '@stop_'.count($this->lines);
                        $prefix[] = new T\Expression(new E\Assign(new E\Variable($flag),
                            new E\ConstFetch(new PhpParser\Node\Name('true'))));
                    }
                    $tail = [new T\If_($inner->cond,['stmts'=>$prefix,
                        'else'=>new T\Else_(array_reverse($tail))])];
                    continue;
                }
            }
            $tail[] = $inner;
        }
        if ($flag !== null) $this->variables[$flag] = 'Bool(false)';
        foreach (array_reverse($tail) as $inner) $this->statement($inner,$owner);
        if ($terminal) return 'Bool(true)';
        return $flag === null ? null : $this->localValue($flag);
    }

    private function updateArray(E\ArrayDimFetch $target, ?E $expr): void
    {
        if ($target->var instanceof E\Variable && $target->var->name==='GLOBALS' &&
            $target->dim instanceof S\String_ && preg_match('/^__[a-z][a-z0-9_]+$/D',$target->dim->value)) {
            if ($expr) $this->invoke('(Registry::$testGlobals[$args[0]]=$args[1])',[$this->value($target->dim),$this->value($expr)]);
            else $this->invoke('(static function($k){unset(Registry::$testGlobals[$k]);})($args[0])',[$this->value($target->dim)]);
            return;
        }
        $path = [];
        for ($root=$target;$root instanceof E\ArrayDimFetch;$root=$root->var) array_unshift($path,$root->dim);
        $property = $expr && $root instanceof E\PropertyFetch && $root->name instanceof Identifier;
        must($property || ($root instanceof E\Variable && is_string($root->name)),$root,'local array required');
        $values = [$property ? $this->value($root->var) : null];
        $slot = $property ? '$args[0]->'.$root->name : '$items';
        foreach ($path as $index=>$dim) {
            // Removing integer keys loses PHP's next append index during transport.
            $lastUnset = !$expr && $index===count($path)-1;
            if ($lastUnset && $dim instanceof PhpParser\Node\Scalar) {
                must($dim instanceof PhpParser\Node\Scalar\String_ && ($this->simpleKey($dim) || $target->getAttribute('noAppend')),$target,'unset string keys only');
            }
            if (!$dim) $slot .= '[]';
            else {
                $slot .= '[$args['.count($values).']]';
                $key = $this->value($dim);
                if ($lastUnset && !$dim instanceof PhpParser\Node\Scalar) {
                    $key = $this->invoke('stringOffset($args[0])',[$key]);
                }
                $values[] = $key;
            }
        }
        if ($expr) {
            $statement = $slot.' = $args['.count($values).'];';
            $values[] = $this->value($expr);
        } else $statement = 'unset('.$slot.');';
        if ($property) {
            $this->invoke('(static function(array $args) { '.$statement.' })($args)',$values);
            return;
        }
        // A callback in the index or RHS may have already modified the same array.
        if ($expr && $root instanceof E\Variable && is_string($root->name) &&
            $root->name!=='GLOBALS' && $root->name!=='this' && !str_starts_with($root->name,'_') &&
            !isset($this->variables[$root->name]) && count($path)>0 && !array_filter($path,fn($dim)=>$dim && !$this->simpleKey($dim)))
            $this->assignLocal($root->name,'Array(vec![])');
        $values[0] = $this->value($root);
        $binding = '(static function(array $items,array $args) { '.$statement.' return $items; })($args[0],$args)';
        // A loop's state is already a private copy. Avoid serializing the
        // whole prefix on every append. PHP assigns keys for sparse arrays.
        $state = $this->activeArraySlots[$root->name] ?? null;
        if ($expr && $path===[null] && $state !== null && !$this->references &&
            ($this->variables[$root->name] ?? null)===$state) {
            $this->appendedSlots[$state] = true;
            $item = '_append_'.count($this->lines);
            $this->lines[] = "let $item = ".$values[1].';';
            $this->lines[] = "if $state.is_list() { $state.push_item($item)?; } else {";
            $fallback = $this->invoke($binding,[$state.'.clone()',$item]);
            $this->lines[] = "$state = $fallback; }";
            return;
        }
        $this->assignLocal($root->name,$this->invoke($binding,$values));
    }

    private function forgetWrites($stmt): void
    {
        $finder = new PhpParser\NodeFinder;
        $nodes = is_array($stmt) ? $stmt : [$stmt];
        foreach ($finder->find($nodes,static fn($n)=>$n instanceof E\Assign || $n instanceof E\AssignOp ||
            $n instanceof E\PreInc || $n instanceof E\PostInc || $n instanceof E\PreDec || $n instanceof E\PostDec || $n instanceof T\Unset_) as $write) {
            $targets = $write instanceof T\Unset_ ? $write->vars : [$write->var];
            // Writing $items[$key] changes the collection, not its key.
            foreach ($targets as $i=>$target) {
                while ($target instanceof E\ArrayDimFetch) $target = $target->var;
                $targets[$i] = $target;
            }
            // A property assignment mutates the object behind its handle.
            // The local holding that handle remains valid outside the block.
            $targets = array_filter($targets,static fn($target)=>!$target instanceof E\PropertyFetch);
            foreach ($finder->findInstanceOf($targets,E\Variable::class) as $var) {
                if (is_string($var->name) && !isset($this->references[$var->name])) unset($this->variables[$var->name]);
            }
        }
        foreach ($finder->findInstanceOf($nodes,E\FuncCall::class) as $call) {
            if (called($call,['parse_str']) && ($call->args[1]->value ?? null) instanceof E\Variable &&
                is_string($call->args[1]->value->name) && !isset($this->references[$call->args[1]->value->name])) unset($this->variables[$call->args[1]->value->name]);
        }
        foreach ($finder->findInstanceOf($nodes,T\Catch_::class) as $catch) {
            if ($catch->var && !isset($this->references[$catch->var->name])) unset($this->variables[$catch->var->name]);
        }
        foreach ($finder->findInstanceOf($nodes,T\Foreach_::class) as $loop) {
            $targets = array_filter([$loop->keyVar,$loop->valueVar]);
            foreach ($finder->findInstanceOf($targets,E\Variable::class) as $target) {
                if (is_string($target->name)) unset($this->variables[$target->name]);
            }
        }
    }

    private function unpackList(E\List_ $list, string $value): void
    {
        $source = '_list_'.count($this->lines);
        $this->lines[] = "let $source = $value;";
        foreach ($list->items as $index=>$item) {
            if (!$item) continue;
            $var = $item->value;
            $property = $var instanceof E\PropertyFetch && $var->name instanceof Identifier &&
                $var->var instanceof E\Variable && is_string($var->var->name);
            must(!$item->byRef && !$item->unpack && ($property || $var instanceof E\List_ ||
                ($var instanceof E\Variable && is_string($var->name))),$item,'list target');
            must(!$item->key || $this->simpleKey($item->key),$item,'list index');
            $key = $item->key ? $this->key($item->key) : "Int($index)";
            $local = '_item_'.count($this->lines);
            $this->lines[] = "let $local = $source.get(&$key)?;";
            if ($var instanceof E\List_) $this->unpackList($var,$local);
            elseif ($property) {
                $object = $this->value($var->var);
                $this->invoke('($args[0]->'.$var->name.' = $args[1])',[$object,$local]);
            } else $this->assignLocal($var->name,$local);
        }
    }

    private function countedLoop(T\For_ $loop, $owner): void
    {
        must(count($loop->cond)===1 && count($loop->loop)===1,$loop,'for clauses');
        $step = $loop->loop[0];
        $init = $loop->init[0] ?? null;
        $cond = $loop->cond[0];
        if (!$init && $step instanceof E\MethodCall && $step->var instanceof E\Variable &&
            is_string($step->var->name) && isset($this->variables[$step->var->name])) {
            $init = new E\Assign($step->var,$step->var);
        }
        // A computed bound must be read after each step, including after continue.
        if ($init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            (count($loop->init)!==1 || ($cond instanceof E\BinaryOp && $cond->right instanceof E\Variable &&
                (new PhpParser\NodeFinder)->findFirst($loop->stmts,static fn($node)=>
                    $node instanceof E\Assign && $node->var instanceof E\Variable && $node->var->name===$init->var->name)) ||
                (new PhpParser\NodeFinder)->findFirstInstanceOf($loop->stmts,T\Break_::class) ||
                $step instanceof E\AssignOp\Plus || $step instanceof E\AssignOp\Minus ||
                !($cond instanceof E\BinaryOp\Smaller || $cond instanceof E\BinaryOp\SmallerOrEqual) ||
                !$init->expr instanceof PhpParser\Node\Scalar\Int_ ||
                !($cond->right instanceof PhpParser\Node\Scalar\Int_ || $cond->right instanceof E\Variable))) {
            $name = $init->var->name;
            $target = $step instanceof E\MethodCall ? $step->var :
                (($step instanceof E\PostInc || $step instanceof E\PreInc ||
                    $step instanceof E\PostDec || $step instanceof E\PreDec ||
                    $step instanceof E\Assign || $step instanceof E\AssignOp\Plus || $step instanceof E\AssignOp\Minus) ? $step->var : null);
            must($target instanceof E\Variable && $target->name === $name && !isset($this->references[$name]),
                $loop,'unsupported loop step');
            // Initializers run once, left to right, including on zero trips.
            foreach ($loop->init as $entry) {
                must($entry instanceof E\Assign && $entry->var instanceof E\Variable,$loop,'for assignment');
                $this->statement(new T\Expression($entry),$owner);
            }
            $outer = $this->variables;
            $this->forgetWrites($loop);
            $start = count($this->lines);
            $this->lines[] = 'loop {';
            $this->loopBody($loop->stmts,$outer,[],$start,$owner,dynamic:$loop);
            $this->lines[] = '}';
            return;
        }
        must($init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            $init->expr instanceof PhpParser\Node\Scalar\Int_ &&
            ($cond instanceof E\BinaryOp\Smaller || $cond instanceof E\BinaryOp\SmallerOrEqual) &&
            $cond->left instanceof E\Variable && $cond->left->name===$init->var->name &&
            ($cond->right instanceof PhpParser\Node\Scalar\Int_ || $cond->right instanceof E\Variable) &&
            ($step instanceof E\PostInc || $step instanceof E\PreInc) &&
            $step->var instanceof E\Variable && $step->var->name===$init->var->name,$loop,'for counter');
        must(!isset($this->references[$init->var->name]) &&
            !($cond->right instanceof E\Variable && isset($this->references[$cond->right->name])),$loop,'shared loop counter or limit');
        $outer = $this->variables;
        $this->forgetWrites($loop);
        $id = count($this->lines);
        $range = $cond instanceof E\BinaryOp\Smaller ? '..' : '..=';
        if ($cond->right instanceof E\Variable) {
            $value = $this->value($cond->right);
            $limit = "_limit_$id";
            $this->lines[] = 'let Int('.$limit.') = '.$value.' else { return Err("expected integer loop bound".into()); };';
        } else $limit = $cond->right->value.'i64';
        $this->lines[] = "for _index_$id in ".$init->expr->value.'i64'.$range.$limit.' {';
        $this->lines[count($this->lines)-1] .= "\nlet _counter_$id = Int(_index_$id);";
        if ($cond->right instanceof PhpParser\Node\Scalar\Int_ && ($init->expr->value < $cond->right->value ||
            ($range==='..=' && $init->expr->value===$cond->right->value)))
            $this->retainLoopAssignments($loop->stmts,$outer,[$init->var->name=>true]);
        $this->variables[$init->var->name] = "_counter_$id";
        $this->loopBody($loop->stmts,$outer,[$init->var->name=>true],count($this->lines)-1,$owner,$init->var->name);
        $this->lines[] = '}';
    }

    private function terminalTry($last,array $prefix): bool
    {
        if (!$last instanceof T\TryCatch || $last->catches || !$last->finally) return false;
        $body = $this->functionBody($last->stmts);
        if (!end($body) instanceof T\Return_) return false;
        $finder = new PhpParser\NodeFinder;
        if ($finder->findFirstInstanceOf($prefix,T\Return_::class)) {
            $outerReturns=new class extends PhpParser\NodeVisitorAbstract {
                public bool $found=false;
                public function enterNode(PhpParser\Node $node) {
                    if ($node instanceof PhpParser\Node\FunctionLike) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                    if ($node instanceof T\Return_) $this->found=true;
                    return null;
                }
            };
            (new PhpParser\NodeTraverser($outerReturns))->traverse($prefix);
            if ($outerReturns->found) return false;
        }
        foreach (array_slice($body,0,-1) as $stmt) {
            if (!$finder->findFirstInstanceOf([$stmt],T\Return_::class)) continue;
            if ($stmt instanceof T\If_ && !$stmt->elseifs && !$stmt->else && count($stmt->stmts)===1 &&
                $stmt->stmts[0] instanceof T\Return_ && $stmt->stmts[0]->expr) continue;
            // Direct foreach chains can return from the guarded Result<Value> closure.
            if (!$stmt instanceof T\Foreach_) return false;
            while ($stmt instanceof T\Foreach_) {
                $block = $stmt->stmts;
                $stmt = array_pop($block);
                if ($finder->findFirstInstanceOf($block,T\Return_::class)) return false;
            }
            if (!$stmt instanceof T\Return_ || !$stmt->expr) return false;
        }
        return true;
    }

    // Compute the return value before cleanup, and run cleanup on both
    // service errors and failed Rust assertions.
    private function guardedReturn(T\TryCatch $last,$owner): string
    {
        $id = count($this->lines);
        $savedLocals = $this->variables;
        $this->lines[] = "let _pending_$id = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Value> {";
        $body = $this->functionBody($last->stmts);
        $exit = array_pop($body);
        foreach ($body as $stmt) $this->statement($stmt,$owner);
        $result = $this->functionResult($owner,$exit->expr);
        $this->lines[] = "Ok($result) }));";
        $this->variables = $savedLocals;
        $this->forgetWrites($last->stmts);
        foreach ($last->finally->stmts as $stmt) $this->statement($stmt);
        $this->lines[] = "let _returned_$id = match _pending_$id { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) };";
        return "_returned_$id";
    }

    private function tryFinally(T\TryCatch $stmt, $owner): void
    {
        $id = count($this->lines);
        $saved = $this->variables;
        $exports = [];
        if ($stmt->finally && !$stmt->catches) {
            foreach ($stmt->stmts as $inner) {
                if ($inner instanceof T\Expression && $inner->expr instanceof E\Assign &&
                    $inner->expr->var instanceof E\Variable && is_string($key=$inner->expr->var->name) &&
                    !isset($this->references[$key])) $exports[$key] = '_export_'.$id.'_'.count($exports);
            }
        }
        if ($stmt->finally) {
            $type = $exports ? '[Value; '.count($exports).']' : '()';
            $this->lines[] = "let _outcome_$id = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<$type> {";
        }
        $tryBody = $this->functionBody($stmt->stmts);
        $return = $owner && !$stmt->finally && $stmt->catches && end($tryBody) instanceof T\Return_
            ? array_pop($tryBody) : null;
        if ($stmt->catches) {
            $type = $return ? 'Value' : '()';
            $this->lines[] = "let _attempt_$id = (|| -> Result<$type> {";
        }
        foreach ($tryBody as $inner) $this->statement($inner);
        // Shared slots survive the Rust closure. Expose only locals initialized
        // on every path that reaches the next statement.
        $available = array_intersect_assoc($this->variables,$this->references);
        $returned = [];
        foreach ($exports as $key=>$slot) {
            must(isset($this->variables[$key]),$stmt,'undefined try result');
            $returned[] = $this->localValue($key);
        }
        if ($return) $result = $this->functionResult($owner,$return->expr);
        $this->variables = $saved;
        $this->forgetWrites($stmt->stmts);
        if ($stmt->catches) {
            $this->lines[] = $return ? "Ok($result) })();" : "Ok(()) })();";
            if ($return) $this->lines[] = "let _attempt_$id: Result<()> = match _attempt_$id { Ok(v) => return Ok(v), Err(e) => Err(e) };";
            if ($failure = $stmt->getAttribute('successFailure')) {
                $this->lines[] = "if _attempt_$id.is_ok() {";
                $this->statement($failure);
                $this->lines[] = '}';
            }
            if ($flag = $stmt->getAttribute('loopResult')) {
                $predicate = $stmt->getAttribute('retryOnError') ? 'is_err' : 'is_ok';
                $this->lines[] = "let _jump_$id = Bool(_attempt_$id.$predicate());";
                $this->variables[$flag] = "_jump_$id";
            }
            $this->lines[] = "if let Err(error) = _attempt_$id {";
            $this->lines[] = 'let error = error.downcast::<ServiceException>()?;';
            $outer = $this->variables;
            foreach ($stmt->catches as $i=>$catch) {
                $tests = [];
                foreach ($catch->types as $type) {
                    $class = quoteRs(ltrim($this->name($type),'\\'));
                    $tests[] = 'error.classes.check("toContain",&text('.$class.'))?';
                }
                $this->lines[] = ($i?'else ':'').'if '.implode(' || ',$tests).' {';
                if ($catch->var) {
                    $local = '_caught_'.count($this->lines);
                    $this->lines[] = "let $local = error.exception.clone();";
                    $this->assignLocal($catch->var->name,$local);
                }
                $body = $this->functionBody($catch->stmts);
                // Only return from an enclosing helper or callback. A finally
                // block introduces another Rust closure and owns its cleanup.
                $return = $owner && !$stmt->finally && end($body) instanceof T\Return_ ? array_pop($body) : null;
                foreach ($body as $inner) $this->statement($inner,$stmt->finally ? null : $owner);
                if ($return) {
                    $result = $this->functionResult($owner,$return->expr);
                    $this->lines[] = "return Ok($result);";
                }
                $this->lines[] = '}';
                if (!$return && !$stmt->getAttribute('retryOnError'))
                    $available = array_intersect_assoc($available,$this->variables);
                $this->variables = $outer;
            }
            $this->lines[] = 'else { return Err(error); } }';
            $this->forgetWrites($stmt->catches);
        }
        if ($stmt->finally) {
            $this->lines[] = $exports ? 'Ok(['.implode(',',$returned).']) }));' : 'Ok(()) }));';
            foreach ($stmt->finally->stmts as $inner) $this->statement($inner);
            $prefix = $exports ? 'let ['.implode(',',$exports).'] = ' : '';
            $this->lines[] = $prefix."match _outcome_$id { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) };";
            $this->variables = $exports + $this->variables;
            $this->forgetWrites($stmt->finally->stmts);
        }
        $this->variables += $available;
    }

    // Only loops proven to run at least once can introduce these locals.
    // Reject reads before assignment, including those in an earlier initializer.
    private function retainLoopAssignments(array $body, array &$outer, array $targets): void
    {
        $seen = [];
        $finder = new PhpParser\NodeFinder;
        foreach ($body as $stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign ||
                !$stmt->expr->var instanceof E\Variable || !is_string($name=$stmt->expr->var->name)) break;
            foreach ($finder->findInstanceOf($stmt->expr->expr,E\Variable::class) as $read) {
                if (!is_string($read->name)) break 2;
                $seen[$read->name] = true;
            }
            if (!isset($outer[$name]) && !isset($targets[$name]) && !isset($seen[$name]) &&
                !isset($this->references[$name])) $outer[$name] = 'Null';
        }
    }

    // Fuse a local, single-yield projection into its consumer. Evaluate the
    // value before the consumer body even when that body immediately continues.
    private function projectedIteration(T\Foreach_ $loop,$owner): bool
    {
        $call = $loop->expr;
        if (!$call instanceof E\FuncCall || !$call->name instanceof PhpParser\Node\Name ||
            !$call->name->isUnqualified() || !$loop->keyVar instanceof E\Variable ||
            !$loop->valueVar instanceof E\Variable) return false;
        $entry = $this->helpers[(string)$call->name] ?? null;
        if (!$entry || $entry[1]!==null) return false;
        $fn = $entry[0];
        if (!$fn instanceof T\Function_ || count($fn->params)!==1 || $fn->attrGroups || $fn->byRef ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='iterable' || count($fn->stmts)!==1 ||
            !($inner=$fn->stmts[0]) instanceof T\Foreach_ || $inner->keyVar || $inner->byRef ||
            !$inner->valueVar instanceof E\Variable || count($inner->stmts)!==1 ||
            !$inner->stmts[0] instanceof T\Expression || !($yield=$inner->stmts[0]->expr) instanceof E\Yield_ ||
            !$yield->key || !$yield->value || !$inner->expr instanceof E\MethodCall) return false;
        $param = $fn->params[0];
        must(!$param->byRef && !$param->variadic && !$param->attrGroups && $param->type instanceof Identifier &&
            (string)$param->type==='string',$param,'generator parameter');
        $arg = $call->args ? argsOf($call,1)[0] : $param->default;
        must($arg instanceof S\String_,$call,'literal generator argument');
        $item = '@item_'.count($this->lines);
        $visitor = new class($param->var->name,$inner->valueVar->name,$item,$arg) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private string $input,private string $entry,private string $local,private E $arg) {}
            public function enterNode(PhpParser\Node $node) {
                if (!$node instanceof E\Variable) return null;
                if ($node->name===$this->input) return clone $this->arg;
                must($node->name===$this->entry,$node,'generator scope');
                return new E\Variable($this->local);
            }
        };
        [$source,$key,$value] = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))
            ->traverse([$inner->expr,$yield->key,$yield->value]);
        $body = [new T\Expression(new E\Assign($loop->keyVar,$key)),
            new T\Expression(new E\Assign($loop->valueVar,$value)),...$loop->stmts];
        $this->eachArray(new T\Foreach_($source,new E\Variable($item),['stmts'=>$body]),$owner);
        return true;
    }

    private function eachArray(T\Foreach_ $loop, $owner): void
    {
        if ($loop->byRef && !$loop->stmts && !$loop->keyVar && $loop->valueVar instanceof E\Variable &&
            is_string($key=$loop->valueVar->name) && !isset($this->variables[$key]) &&
            $loop->expr instanceof E\PropertyFetch && $loop->expr->name instanceof Identifier) {
            $box=$this->invoke('(static function($o){$b=new \stdClass;foreach($o->'.$loop->expr->name.' as &$v){} $b->value=&$v;return $b;})($args[0])',
                [$this->value($loop->expr->var)]);
            $cell='_promoted_'.count($this->lines);
            $this->lines[]="let $cell = $box;";
            $this->variables[$key]=$cell;
            return;
        }
        must(!$loop->byRef,$loop,'reference iteration');
        if ($this->projectedIteration($loop,$owner)) return;
        if ($this->references) {
            $targets = array_filter([$loop->keyVar,$loop->valueVar]);
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($targets,E\Variable::class) as $target) {
                must(is_string($target->name) && !isset($this->references[$target->name]),$target,'shared foreach target');
            }
        }
        $value = $this->value($loop->expr);
        $outer = $this->variables;
        $this->forgetWrites($loop);
        $id = count($this->lines);
        $targets = [];
        foreach (['key'=>$loop->keyVar,'value'=>$loop->valueVar] as $role=>$target) {
            if (!$target || ($role==='value' && $target instanceof E\List_)) continue;
            must($target instanceof E\Variable && is_string($target->name),$loop,'loop variable');
            $targets[$target->name] = true;
            $this->variables[$target->name] = '_'.$role.'_'.$id;
        }
        $start = $this->beginIteration($value,$id,!$this->calls || $loop->expr instanceof E\Array_);
        if ($loop->valueVar instanceof E\List_) {
            $before = $this->variables;
            $this->unpackList($loop->valueVar,"_value_$id");
            $targets += array_diff_assoc($this->variables,$before);
        }
        if (($loop->expr instanceof E\Array_ && $loop->expr->items &&
            !array_filter($loop->expr->items,static fn($item)=>!$item || $item->unpack)) ||
            (called($loop->expr,['range']) && count($loop->expr->args)===2))
            $this->retainLoopAssignments($loop->stmts,$outer,$targets);
        if ($owner && $loop->stmts && $loop->stmts[array_key_last($loop->stmts)] instanceof T\Return_ &&
            !array_filter(array_slice($loop->stmts,0,-1),static fn($s)=>!$s instanceof T\Expression)) {
            $body = $loop->stmts;
            $last = array_pop($body);
            foreach ($body as $stmt) $this->statement($stmt,$owner);
            $result = $this->functionResult($owner,$last->expr);
            $this->lines[] = "return Ok($result); }";
            // Only the empty iterator can reach the following statement.
            $this->variables = $outer;
            return;
        }
        $this->loopBody($loop->stmts,$outer,$targets,$start,$owner);
        $this->lines[] = '}';
    }

    private function beginIteration(string $value, int $id, bool $arrayOnly): int
    {
        if ($arrayOnly) {
            $this->lines[] = "let Array(_entries_$id) = $value else { return Err(\"expected array for foreach\".into()); };";
            $start = count($this->lines);
            $this->lines[] = "for (_key_$id, _value_$id) in _entries_$id {";
        } else {
            // Array values stay in Rust. Only PHP iterators need a round trip per entry.
            $this->lines[] = "let (mut _items_$id, _pull_$id) = match $value {";
            $this->lines[] = 'Array(items) => (items.into_iter(), None),';
            $this->lines[] = 'source @ Object(_) => {';
            $pull = $this->invoke('iteration($args[0])',['source']);
            $this->lines[] = "(Vec::new().into_iter(), Some($pull)) },";
            $this->lines[] = '_ => return Err("expected iterable for foreach".into()), };';
            $start = count($this->lines);
            $this->lines[] = 'loop {';
            $this->lines[] = "let (_key_$id, _value_$id) = if let Some(pull) = &_pull_$id {";
            $pair = $this->invoke('$args[0]()',['pull.clone()']);
            $this->lines[] = "if $pair == Null { break; }";
            $this->lines[] = "($pair.get(&Int(0))?, $pair.get(&Int(1))?)";
            $this->lines[] = "} else if let Some(pair) = _items_$id.next() { pair } else { break };";
        }
        return $start;
    }

    // A successful guard can finish a test early. Keep the remaining
    // statements in the else arm so cleanup and the check counter still run.
    private function testStatements(array $body, bool $setup = false): array
    {
        foreach ($body as $i=>$stmt) {
            if ($stmt instanceof T\Unset_ && count($stmt->vars)===1 &&
                ($target=$stmt->vars[0]) instanceof E\ArrayDimFetch && $target->var instanceof E\Variable &&
                $target->dim instanceof PhpParser\Node\Scalar\String_ && ctype_digit($target->dim->value) &&
                !(new PhpParser\NodeFinder)->findFirst(array_slice($body,$i+1),static fn($n)=>
                    ($n instanceof E\ArrayDimFetch && !$n->dim) || $n instanceof E\AssignRef ||
                    called($n,['array_push']))) $target->setAttribute('noAppend',true);
            if (!$setup && $i>0 && $stmt instanceof T\If_ && !$stmt->elseifs && !$stmt->else &&
                count($stmt->stmts)===1 && $stmt->stmts[0] instanceof T\Return_ && !$stmt->stmts[0]->expr &&
                $stmt->cond instanceof E\BooleanNot && called($stmt->cond->expr,['is_array'])) {
                $body[$i]=new T\If_($stmt->cond->expr,['stmts'=>array_slice($body,$i+1)]);
                $body=array_slice($body,0,$i+1);
                break;
            }
        }
        // A short-lived alias for a scalar array entry, updated on the
        // next line and never read again, can be written through directly.
        foreach ($body as $i=>$stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\AssignRef ||
                !$stmt->expr->var instanceof E\Variable || !is_string($key=$stmt->expr->var->name) ||
                !$stmt->expr->expr instanceof E\ArrayDimFetch ||
                !(($next=$body[$i+1] ?? null) instanceof T\Expression) || !$next->expr instanceof E\Assign ||
                !$next->expr->var instanceof E\Variable || $next->expr->var->name!==$key ||
                (new PhpParser\NodeFinder)->findFirst(array_slice($body,$i+2),
                    static fn($n)=>$n instanceof E\Variable && $n->name===$key)) continue;
            $entry=$stmt->expr->expr;
            while ($entry instanceof E\ArrayDimFetch && $this->simpleKey($entry->dim)) $entry=$entry->var;
            if (!$entry instanceof E\Variable || $entry->name===$key) continue;
            $body[$i]=new T\Expression(new E\Assign($stmt->expr->var,$stmt->expr->expr));
            $body[$i+1]=new T\Expression(new E\Assign($stmt->expr->expr,$next->expr->expr));
        }

        $body = $this->functionBody($body);
        $n = count($body);
        // A terminal catch that checks the exception and returns skips the
        // failure on the success path. Keep that failure outside the try.
        if (!$setup && $n>=2 && ($attempt=$body[$n-2]) instanceof T\TryCatch &&
            !$attempt->finally && count($attempt->catches)===1 && $body[$n-1] instanceof T\Expression) {
            $failure = $body[$n-1]->expr;
            $catch = clone $attempt->catches[0];
            $catch->stmts = $this->functionBody($catch->stmts);
            $last = array_pop($catch->stmts);
            if ($last instanceof T\Return_ && !$last->expr && $catch->stmts &&
                ($failure instanceof E\Throw_ || ($failure instanceof E\MethodCall &&
                    $failure->var instanceof E\Variable && $failure->var->name==='this' &&
                    $failure->name instanceof Identifier && (string)$failure->name==='fail'))) {
                $body[$n-2] = clone $attempt;
                $body[$n-2]->catches = [$catch];
                $body[$n-2]->setAttribute('successFailure',array_pop($body));
            }
        }
        $tail = [];
        foreach (array_reverse($body) as $stmt) {
            if ($stmt instanceof T\If_ && !$stmt->else && !$stmt->elseifs && $stmt->stmts && ($setup || count($stmt->stmts)>1 ||
                ($stmt->cond instanceof E\BooleanNot && called($stmt->cond->expr,['is_dir'])))) {
                $prefix = $stmt->stmts;
                $last = array_pop($prefix);
                if ($last instanceof T\Return_ && !$last->expr) {
                    $tail = [new T\If_($stmt->cond,['stmts'=>$prefix,
                        'else'=>new T\Else_(array_reverse($tail))])];
                    continue;
                }
            }
            $tail[] = $stmt;
        }
        return array_reverse($tail);
    }

    private function functionBody(array $body): array
    {
        // A terminal argument vector forwarded immediately to reflection
        // does not escape. Keep each argument's reference flag on the call.
        $last=$body ? $body[array_key_last($body)] : null;
        $prev=$body[count($body)-2] ?? null;
        if ($prev instanceof T\Expression && ($assign=$prev->expr) instanceof E\Assign &&
            $assign->var instanceof E\Variable && $assign->expr instanceof E\Array_ &&
            array_filter($assign->expr->items,static fn($item)=>$item?->byRef) &&
            $last instanceof T\Expression && ($call=$last->expr) instanceof E\MethodCall &&
            $call->name instanceof Identifier && (string)$call->name==='invokeArgs' &&
            ($call->args[1]->value ?? null) instanceof E\Variable &&
            $call->args[1]->value->name===$assign->var->name && $call->var instanceof E\Variable &&
            ($call->args[0]->value instanceof E\Variable || called($call->args[0]->value,['app']))) {
            array_pop($body);
            array_pop($body);
            $last=clone $last;
            $last->expr=clone $call;
            $last->expr->args[1]=new PhpParser\Node\Arg($assign->expr);
            $body[]=$last;
        }
        foreach ($body as $i=>$loop) {
            if (!$loop instanceof T\Foreach_ || !$loop->byRef || $loop->keyVar ||
                !$loop->valueVar instanceof E\Variable || !$loop->expr instanceof E\ArrayDimFetch ||
                !$loop->expr->var instanceof E\Variable || !$loop->expr->dim instanceof PhpParser\Node\Scalar\String_ ||
                !(($next=$body[$i+1] ?? null) instanceof T\Unset_) || count($next->vars)!==1 ||
                !$next->vars[0] instanceof E\Variable || $next->vars[0]->name!==$loop->valueVar->name) continue;
            $root=$loop->expr->var->name;
            if ((new PhpParser\NodeFinder)->findFirst($loop->stmts,static fn($n)=>
                ($n instanceof E\Variable && $n->name===$root) || $n instanceof T\Continue_ || $n instanceof T\Break_ ||
                $n instanceof T\Return_ || $n instanceof E\Closure || $n instanceof E\AssignRef)) continue;
            $copy=clone $loop;
            $copy->byRef=false;
            $copy->keyVar=new E\Variable('_iterationKey'.$loop->getStartLine());
            $copy->stmts[]=new T\Expression(new E\Assign(new E\ArrayDimFetch($loop->expr,$copy->keyVar),$loop->valueVar));
            $body[$i]=$copy;
        }
        // The parser can attach trailing comments to an empty statement after a return.
        return array_values(array_filter($body,static fn($stmt)=>!$stmt instanceof T\Nop));
    }

    private function functionResult($owner, $expr): string
    {
        if ($owner->returnType instanceof Identifier && (string)$owner->returnType==='never') {
            if ($expr) $this->value($expr);
            return $this->invoke('(throw new \\LogicException("never-returning function returned"))',[]);
        }
        if ($owner->returnType instanceof Identifier && (string)$owner->returnType==='void') {
            must(!$expr,$owner,'void function with value');
            return 'Null';
        }
        return $this->checkedType($owner->returnType,$expr ? $this->value($expr) : 'Null');
    }

    private function returnGuard($owner, T\If_ $stmt): bool
    {
        // Return only from the Rust closure dedicated to this helper or callback.
        $body = $this->functionBody($stmt->stmts);
        if (!$stmt->else && !$stmt->elseifs && end($body) instanceof T\Return_) {
            $saved = $this->variables;
            $condition = $this->block($stmt->cond);
            // Every operand of an OR guard has run if execution continues.
            $tests = [$stmt->cond];
            while ($tests) {
                $test = array_pop($tests);
                if ($test instanceof E\BinaryOp\BooleanOr) {
                    $tests[] = $test->left;
                    $tests[] = $test->right;
                    continue;
                }
                if ($test instanceof E\BooleanNot) $test = $test->expr;
                if ($test instanceof E\BinaryOp && in_array($test->getOperatorSigil(),['===','!==','==','!=','>','>=','<','<='],true))
                    $test = $test->left;
                if (called($test,['preg_match','preg_match_all']) && ($test->args[2]->value ?? null) instanceof E\Variable) {
                    $name = $test->args[2]->value->name;
                    if (isset($this->references[$name])) $saved[$name] = $this->references[$name];
                }
            }
            $this->lines[] = 'if ('.$condition.').truthy() {';
            $return = array_pop($body);
            foreach ($body as $inner) $this->statement($inner,$owner);
            $result = $this->functionResult($owner,$return->expr);
            $this->lines[] = "return Ok($result); }";
            $this->variables = $saved;
            return true;
        }
        return false;
    }

    private function callback(E\ArrowFunction|E\Closure $callback, bool $ignoreExpectationResult = false,bool $outputParameters = false): string
    {
        must(!$callback->byRef && !$callback->attrGroups,$callback,'callback signature');
        $outer = $this->variables;
        $outerRefs = $this->references;
        $outerOutputs=$this->callbackOutputs;
        $this->callbackOutputs=array_filter($outerOutputs,static fn($key)=>str_starts_with($key,'this->'),ARRAY_FILTER_USE_KEY);
        $captures = $shared = [];
        if ($callback instanceof E\Closure) {
            foreach ($callback->uses as $use) {
                $key = $use->var->name;
                must(isset($outer[$key]),$use,'unavailable capture');
                if ($use->byRef) {
                    must(($outerRefs[$key] ?? null)===$outer[$key],$use,'unbound shared capture');
                    $shared[$key] = $outer[$key];
                }
                $captures[$key] = $outer[$key];
            }
        } else {
            $captures = $outer;
        }
        $parameters = $arguments = $outputs = [];
        $name = '_callback_'.count($this->lines);
        $this->lines[] = "let $name = {";
        $inner = [];
        foreach ($captures as $var=>$id) {
            $local = (isset($shared[$var]) && str_starts_with($id,'_promoted_') ? '_promoted_' : '_capture_').count($this->lines);
            $value = isset($shared[$var]) ? $id.'.clone()' : $this->localValue($var);
            $this->lines[] = "let $local = $value;";
            $inner[$var] = $local;
            if (isset($shared[$var])) $shared[$var] = $local;
        }
        $this->variables = $inner;
        $this->references = $shared;
        // A PHP closure owns its static locals. Allocate once per constructed
        // closure, outside the Rust callback, rather than once per invocation.
        if ($callback instanceof E\Closure) {
            $stmts = $this->functionBody($callback->stmts);
            while (($stmts[0] ?? null) instanceof T\Static_) {
                foreach (array_shift($stmts)->vars as $decl) {
                    $key = $decl->var->name;
                    must(!isset($inner[$key]) && (!$decl->default || $this->literalValue($decl->default)),
                        $decl,'closure static initializer');
                    $initial = $decl->default ? $this->value($decl->default) : 'Null';
                    $slot = '_static_'.count($this->lines);
                    $this->lines[] = "let $slot = std::rc::Rc::new(std::cell::RefCell::new($initial));";
                    $shared[$key] = $this->variables[$key] = $slot;
                }
            }
        }
        $this->lines[] = 'let _checks = _checks.clone();';
        $this->lines[] = 'app.register(move |app, _args| {';
        $this->lines[] = 'let _ = &app;';
        foreach ($callback->params as $i=>$param) {
            must((!$param->byRef || ($outputParameters && !$param->variadic)) && !$param->attrGroups,$param,'callback parameter');
            $default = '';
            if ($param->default) {
                $node = $param->default;
                if ($node instanceof E\ClassConstFetch && $node->class instanceof PhpParser\Node\Name && $node->name instanceof Identifier) {
                    $default = ' = '.$this->name($node->class).'::'.$node->name;
                } elseif ($node instanceof E\PropertyFetch && $node->var instanceof E\ClassConstFetch &&
                    $this->literalValue($node,true)) {
                    $default = ' = '.$this->name($node->var->class).'::'.$node->var->name.'->'.$node->name;
                } else {
                    must($this->literalValue($node),$node,'dynamic callback default');
                    $default = ' = '.(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($node);
                }
            }
            $arg = '$'.$param->var->name;
            $prefix = '';
            if ($param->variadic) {
                must(!$param->default && $i===count($callback->params)-1,$param,'variadic callback parameter');
                $prefix = ($param->type ? $this->typeSignature($param->type).' ' : '').'...';
            }
            if ($param->byRef) {
                $outputs[$i]=$arg;
                $prefix=($param->type ? $this->typeSignature($param->type).' ' : '').'&';
            }
            $parameters[] = $prefix.$arg.$default;
            $arguments[] = $arg;
            $value = $this->checkedType(($param->variadic || $param->byRef) ? null : $param->type,'_args.get('.$i.').ok_or("missing callback argument")?.clone()');
            $local = ($param->byRef ? '_promoted_' : '_arg_').count($this->lines);
            $this->lines[] = "let $local = $value;";
            $this->variables[$param->var->name] = $local;
            if ($param->byRef) $shared[$param->var->name]=$local;
        }
        if ($callback instanceof E\Closure) {
            $this->prepareReferences($stmts,$shared);
            $last = end($stmts);
            if ($this->terminalTry($last,array_slice($stmts,0,-1))) {
                foreach (array_slice($stmts,0,-1) as $stmt) $this->statement($stmt);
                $guarded = $this->guardedReturn($last,$callback);
                $stmts = [];
            }
            $expr = $last instanceof T\Return_ ? array_pop($stmts)->expr : null;
            foreach ($stmts as $stmt) $this->statement($stmt,$callback);
        } else {
            $expr = $callback->expr;
            if (!$callback->returnType && $expr instanceof E\StaticCall && $expr->class instanceof PhpParser\Node\Name &&
                $expr->name instanceof Identifier && str_starts_with((string)$expr->name,'assert') &&
                in_array($this->name($expr->class),['\\Illuminate\\Support\\Facades\\Http','\\Illuminate\\Support\\Facades\\Bus'],true)) {
                $this->fakeCheck($expr);
                $expr=null;
            }
            if ($ignoreExpectationResult && !$callback->returnType) {
                $base = $expr;
                while ($base instanceof E\MethodCall || $base instanceof E\PropertyFetch) $base = $base->var;
                if (called($base,['expect'])) {
                    $this->statement(new T\Expression($expr));
                    $expr = null;
                }
            }
        }
        if ($callback->returnType instanceof Identifier && (string)$callback->returnType==='never') {
            if ($callback instanceof E\Closure) {
                must($last instanceof T\Expression && $last->expr instanceof E\Throw_,$callback,'never callback must throw');
                $value = 'Null'; // The final throw was emitted by statement().
            } else {
                must($expr instanceof E\Throw_,$callback,'never callback must throw');
                $value = $this->value($expr);
            }
        } else $value = $guarded ?? $this->functionResult($callback,$expr);
        $this->lines[] = "Ok($value) }) };";
        $this->variables = $outer;
        $this->references = $outerRefs;
        $this->callbackOutputs=$outerOutputs;
        if ($outputs) {
            // Alias each output slot on the application side. A Rust
            // assignment updates the same property even across callbacks.
            $target='$__callback';
            while (in_array($target,$arguments,true)) $target.='_';
            $setup='';
            foreach ($outputs as $index=>$arg) {
                $box='$__slot'.$index;
                while (in_array($box,$arguments,true)) $box.='_';
                $setup.=$box.'=new \stdClass;'.$box.'->value=&'.$arg.';';
                $arguments[$index]=$box;
            }
            $wrapper='(static fn('.$target.')=>static function('.implode(',',$parameters).') use ('.$target.'){'
                .$setup.'return '.$target.'('.implode(',',$arguments).');})($args[0])';
            return $this->invoke($wrapper,[$name]);
        }
        // A PHP signature preserves named arguments and fills omitted defaults.
        $target = '$args[0]';
        if (in_array('$args',$arguments,true)) {
            $target = '$callback';
            while (in_array($target,$arguments,true)) $target .= '_';
        }
        $wrapper = ($callback->static ? 'static ' : '').'fn('.implode(',',$parameters).') => '.$target.'('.implode(',',$arguments).')';
        if ($target !== '$args[0]') $wrapper = '(static fn('.$target.') => '.$wrapper.')($args[0])';
        return $this->invoke($wrapper,[$name]);
    }
}
