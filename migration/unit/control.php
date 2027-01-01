<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Scalar as S, Identifier};

trait UnitControl
{
    private array $activeArraySlots = [];
    private array $appendedSlots = [];
    private int $tries = 0;

    // Build an expression block so PHP calls in unselected arms never run.
    private function block($expr): string
    {
        $offset = count($this->lines);
        $value = $this->withinBlock(fn()=>$this->value($expr),$expr);
        $body = array_splice($this->lines,$offset);
        return "{\n".implode("\n",$body)."\n".$value."\n}";
    }

    // A ternary can change a local, e.g. $csv ? [] : array_shift($rows).
    // Both arms start with the same locals. Export their changes alongside
    // the expression result, so no binding escapes its Rust block.
    private function ternaryValue(E\Ternary $expr): string
    {
        $cond = $this->value($expr->cond);
        $temp = '_choice_'.count($this->lines);
        if (!$expr->if) {
            $this->lines[] = 'let '.$temp.'_input = '.$cond.';';
            $cond = $temp.'_input';
        }
        $saved = $this->variables;
        $arms = [];
        foreach ([$expr->if,$expr->else] as $arm) {
            $offset = count($this->lines);
            if ($arm && $arm===$expr->if) $this->assumeTrue($expr->cond);
            $result = $arm ? $this->value($arm) : $cond;
            $arms[] = [array_splice($this->lines,$offset),$result,$this->variables];
            $this->variables = $saved;
        }
        $outputs = [];
        foreach (array_intersect_key($arms[0][2],$arms[1][2]) as $name=>$value) {
            if (($saved[$name] ?? null)===$value && $arms[1][2][$name]===$value) continue;
            $outputs[$name] = $temp.'_local_'.count($outputs);
        }
        $blocks = [];
        foreach ($arms as [$lines,$result,$locals]) {
            if ($outputs) {
                $values = [$result];
                $read = '';
                foreach ($outputs as $name=>$_) $values[] = $this->bindingValue($locals[$name],$read);
                $result = $read.'('.implode(',',$values).')';
            }
            $blocks[] = "{\n".implode("\n",$lines)."\n".$result."\n}";
        }
        $this->variables = $outputs + $saved;
        $pattern = $outputs ? '('.$temp.','.implode(',',$outputs).')' : $temp;
        $this->lines[] = 'let '.$pattern.' = if ('.$cond.').truthy() '.$blocks[0].' else '.$blocks[1].';';
        return $temp;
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
        if ($this->testingApi && ($chain=$this->nullableCall($path,$split))!==null) return $chain;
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
        $result = $this->onSomePaths($tail,fn()=>$this->value($tail));
        $this->lines[] = $result.' } };';
        return "_optional_$id";
    }

    // The same as one expression of PHP, when what the calls take can be read before them.
    private function nullableCall(array $path, int $split): ?string
    {
        $plain = static fn($x): bool => $x instanceof E\Variable ? is_string($x->name) && !$x->getAttribute('rustReceiver') : $x instanceof S\Int_ || $x instanceof S\String_ || $x instanceof S\Float_;
        $code = '$args[0]';
        $given = [];
        for ($i=$split;$i>=0;--$i) {
            $node = $path[$i];
            if ($node instanceof E\ArrayDimFetch) {
                if (!$node->dim || !$plain($node->dim)) return null;
                $given[] = $node->dim;
                $code .= '[$args['.count($given).']]';
                continue;
            }
            if (!$node->name instanceof Identifier) return null;
            $code .= ($node instanceof E\NullsafeMethodCall || $node instanceof E\NullsafePropertyFetch ? '?->' : '->').$node->name;
            if ($node instanceof E\PropertyFetch || $node instanceof E\NullsafePropertyFetch) continue;
            // What it writes comes back in another call.
            if ($this->outputPositions($node)) return null;
            if ($node->isFirstClassCallable() || preg_match('/^(?:assert|should|expect|and$)/i',(string)$node->name)) return null;
            $list = [];
            foreach ($node->args as $arg) {
                if ($arg->unpack || $arg->name || $arg->byRef || !$plain($arg->value)) return null;
                // checksArguments() looks at each call by itself.
                if ($this->calledNames && $arg->value instanceof E\Variable) return null;
                $given[] = $arg->value;
                $list[] = '$args['.count($given).']';
            }
            $code .= '('.implode(',',$list).')';
        }
        $values = [$this->value($path[$split]->var)];
        foreach ($given as $value) $values[] = $this->value($value);
        return $this->invoke($code,$values);
    }

    private function returnsCommand($type, array $imports): bool
    {
        if (!$type instanceof PhpParser\Node\Name) return false;
        $parts = $type->getParts();
        if (!$type->isFullyQualified()) $parts[0] = $imports[strtolower($parts[0])] ?? $parts[0];
        return implode('\\',$parts)==='Illuminate\\Testing\\PendingCommand';
    }

    // A PendingCommand only runs when the chain ends. An exit code check in the
    // middle is stored like any other expectation, so it applies after them all.
    private function exitCheckLast(E\MethodCall $expr): E\MethodCall
    {
        $links = [];
        $exit = null;
        for ($base=$expr; $base instanceof E\MethodCall && $base->name instanceof Identifier; $base=$base->var) {
            $name = (string)$base->name;
            if (in_array($name,['assertOk','assertSuccessful','assertFailed','assertExitCode','assertNotExitCode'],true)) {
                if ($exit) return $expr;
                $exit = $base;
            } elseif (preg_match('/^(?:expects|doesntExpect)(?:Output|OutputToContain|Confirmation|Question|Choice|Table|Search)$/D',$name)) {
                $links[] = $base;
            } else break;
        }
        if (!$exit || $exit===$expr) return $expr;
        $tail = $base;
        foreach (array_reverse($links) as $link) {
            $copy = clone $link;
            $copy->var = $tail;
            $tail = $copy;
        }
        $last = clone $exit;
        $last->var = $tail;
        return $last;
    }

    // $command = $this->artisan('x'); $command->expectsOutput('y'); $command->run();
    // Only the last statement runs it. The others add expectations.
    private function deferCommands(array $body): void
    {
        foreach ($body as $i=>$stmt) {
            if (!$stmt instanceof T\Expression || !$stmt->expr instanceof E\Assign || !$stmt->expr->var instanceof E\Variable ||
                !$this->pendingArtisan($stmt->expr->expr)) continue;
            $name = $stmt->expr->var->name;
            $own = static fn($n)=>$n instanceof E\MethodCall && $n->name instanceof Identifier &&
                $n->var instanceof E\Variable && $n->var->name===$name;
            for ($end=$i+1; $end<count($body); $end++) {
                if ($body[$end] instanceof T\Expression && $own($body[$end]->expr) && (string)$body[$end]->expr->name==='run') break;
            }
            if ($end===count($body)) continue;
            foreach ((new PhpParser\NodeFinder)->find(array_slice($body,$i+1,$end-$i-1),$own) as $call) $call->setAttribute('deferredCommand',true);
        }
    }

    private function commandCheck($expr, bool $returnCode = false): ?string
    {
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier) return null;
        if ($expr->getAttribute('deferredCommand')) {
            $result = $this->call('$args[0]->'.$expr->name,$expr,[$this->invoke('pendingCommand($args[0])',[$this->value($expr->var)])]);
            $this->recordCheck();
            return $result;
        }
        $expr = $this->exitCheckLast($expr);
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
        if ($base instanceof E\FuncCall && $base->name instanceof PhpParser\Node\Name &&
            $base->name->isUnqualified() && isset($this->helpers[(string)$base->name])) {
            [$helper,$imports] = $this->helpers[(string)$base->name];
            $direct = $this->returnsCommand($helper->returnType,$imports ?? $this->imports);
        }
        if ($base instanceof E\MethodCall && $base->var instanceof E\Variable && $base->var->name==='this' &&
            $base->name instanceof Identifier) {
            foreach ($this->required as $class) {
                if (isset($this->commandMethods[ltrim($this->name($class),'\\')][(string)$base->name])) $direct = true;
            }
        }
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
        // Laravel checks the status before verifying prompts and output. A
        // Rust assertion after run() would report the wrong failure first.
        $this->markAssertion($expr);
        $pending = $this->call('$args[0]->'.$method,$expr,[$pending]);
        $actual = $this->invoke('$args[0]->run()',[$pending.'.clone()']);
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

    private function ambiguousMatch(E\Match_ $expr): bool
    {
        // A referenced zval changes UnhandledMatchError's message, even after the
        // alias dies. Shared storage alone cannot tell whether that path ran.
        return $expr->cond instanceof E\Variable && is_string($name=$expr->cond->name) &&
            (isset($this->references[$name]) || str_starts_with($this->variables[$name] ?? '','_promoted_')) &&
            !array_any($expr->arms,static fn($arm)=>$arm->conds===null);
    }

    private function selection(E\Match_ $expr,bool $discard=false): string
    {
        must(!$this->ambiguousMatch($expr),$expr,'match without default on a possible reference');
        if (!$expr->arms) return $this->invoke('(static function($value) { return match ($value) {}; })($args[0])',[$this->value($expr->cond)]);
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
            foreach ($arm->conds as $cond) $tests[] = $var.' == '.$this->onSomePaths($cond,fn()=>$this->block($cond));
            $arms[] = 'if '.implode(' || ',$tests).' '.$this->onSomePaths($arm->body,fn()=>$this->matchArm($arm->body,$discard));
        }
        must($arms,$expr,'match requires a conditional arm');
        // PHP throws the error, with the value, as a match without arms does.
        $arms[] = $fallback ? $this->onSomePaths($fallback,fn()=>$this->matchArm($fallback,$discard)) : ($this->calls || $this->tries ? $this->block(new E\Match_(new E\Variable('subject',['rustReceiver'=>$var.'.clone()']))) :
            '{ return Err("unhandled match expression".into()); }');
        $name = '_match_'.count($this->lines);
        $this->lines[] = "let $name = ".implode(' else ',$arms).';';
        return $name;
    }

    // Branches and loops can use existing pages. Creating a handle in a
    // conditional scope would leak it to paths that never constructed it.
    private function nestedStatement(T $inner, $owner): void
    {
        if (!$owner && $this->drivesPage()) {
            $this->caseStatement($inner);
            return;
        }
        if ($this->browser && !$owner && $inner instanceof T\Expression && $inner->expr instanceof E\MethodCall) {
            $root=$inner->expr;
            while ($root instanceof E\MethodCall) $root=$root->var;
            if ($this->browser->browserArgument($root)) {
                must(!isset($this->variables[$root->name]),$inner,'shadowed browser handle');
                $this->caseStatement($inner);
                return;
            }
        }
        $this->statement($inner,$owner);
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
            if ($branch && !$branch instanceof T\Else_) {
                $head .= 'if ('.$this->block($branch->cond).').truthy() ';
                $this->assumeTrue($branch->cond);
            }
            $this->lines[] = $head.'{';
            $this->withinBlock(function () use ($branch,$owner): void {
                foreach ($branch->stmts ?? [] as $inner) $this->nestedStatement($inner,$owner);
            },$stmt);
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
            $read = '';
            foreach ($outputs as $name=>$local) $values[] = $this->bindingValue($scope[$name],$read);
            $this->lines[$line] = $read.'('.implode(',',$values).',) }';
        }
        $this->lines[count($this->lines)-1] .= ';';
        $this->variables = $outputs + $this->variables;
    }

    // The value of a local that leaves a block. A cell that PHP writes stays in the block: $read has the code that reads it.
    private function bindingValue(string $local, string &$read): string
    {
        if (!str_starts_with($local,'_promoted_')) return $local.'.clone()';
        $at = count($this->lines);
        $value = $this->invoke('$args[0]->value',[$local.'.clone()']);
        $read .= implode("\n",array_splice($this->lines,$at))."\n";
        return $value.'.clone()';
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
            // What the condition writes stays written when it ends the loop.
            $changed = array_filter($slots,fn($slot,$name)=>!isset($targets[$name]) && ($this->variables[$name] ?? $slot)!==$slot,ARRAY_FILTER_USE_BOTH);
            if ($changed) {
                $this->lines[] = "let _goes_$start = ($condition).truthy();";
                foreach ($changed as $name=>$slot) {
                    $this->lines[] = "$slot = ".$this->variables[$name].'.clone();';
                    $this->variables[$name] = $slot;
                }
                $this->lines[] = "if !_goes_$start { break; }";
            } else $this->lines[] = 'if !('.$condition.').truthy() { break; }';
            $this->assumeTrue($dynamic instanceof T\While_ ? $dynamic->cond : $dynamic->cond[0]);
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
            // A break leaves the loop without the condition, which can write or call.
            if (isset($stop) && (new PhpParser\NodeFinder)->findFirst($dynamic->cond,static fn($node)=>$node instanceof E\CallLike || $node instanceof E\Assign ||
                $node instanceof E\AssignOp || $node instanceof E\PreInc || $node instanceof E\PostInc || $node instanceof E\PreDec || $node instanceof E\PostDec)) {
                [$go,$again] = ['@go_'.$start,'@again_'.$start];
                $this->lines[] = "let _go_$start = Bool(!($stop).truthy());";
                $this->variables[$go] = "_go_$start";
                $this->variables[$again] = 'Bool(false)';
                $this->branch(new T\If_(new E\Variable($go),['stmts'=>[new T\Expression(new E\Assign(new E\Variable($again),$dynamic->cond))]]),$owner);
                $tail = $this->localValue($again);
                unset($this->variables[$go],$this->variables[$again]);
            } else $tail = $this->value($dynamic->cond);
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
            $mut = $value === $slot && $name !== $keyed && !isset($appended[$slot]) && !isset($changed[$name]) ? '' : 'mut ';
            $read = '';
            $input = $this->bindingValue($outer[$name],$read);
            $this->lines[$start] = $read."let $mut$slot = $input;\n".$this->lines[$start];
            if ($value === $slot) continue;
            // A nested loop returning its private state directly can transfer
            // ownership in both directions. Keep copies for aliases and joins.
            $move = false;
            if (!$this->references && preg_match('/^_state_(\d+)_\d+$/D',$value,$m) &&
                (int)$m[1]>$start && isset($this->lines[(int)$m[1]]) &&
                count(array_keys($this->variables,$value,true))===1) {
                $init = "let mut $value = $slot.clone();";
                $line = $this->lines[(int)$m[1]];
                if (str_contains($line,$init) && !str_contains(substr($line,strpos($line,$init)+strlen($init)),$slot)) {
                    $this->lines[(int)$m[1]] = str_replace($init,"let mut $value = $slot;",$line);
                    $move = true;
                }
            }
            $this->lines[] = $move ? "$slot = $value;" : "$slot = $value.clone();";
        }
        // Every exit of a post-test loop runs the body at least once.
        // Publish the locals assigned on every path, including a guarded break.
        $exits = $kept = [];
        if ($dynamic instanceof T\Do_) foreach (array_diff_key($this->variables,$slots,$saved) as $name=>$value) {
            if (str_starts_with((string)$name,'@') || isset($targets[$name])) continue;
            // A shared one has its cell outside of the loop.
            if (isset($this->references[$name])) {
                must($this->references[$name]===$value,$dynamic,'reference in post-test loop');
                $kept[$name] = $value;
                continue;
            }
            $slot = '_exit_'.$start.'_'.count($exits);
            $this->lines[$start] = "let $slot;\n".$this->lines[$start];
            $exits[$name] = [$slot,$value];
        }
        if ($exits) {
            $this->lines[] = 'if '.(isset($stop) ? '('.$stop.').truthy() || ' : '')."!_again_$start {";
            foreach ($exits as [$slot,$value]) $this->lines[] = "$slot = $value.clone();";
            $this->lines[] = 'break; }';
        } else {
            if (isset($stop)) $this->lines[] = 'if ('.$stop.').truthy() { break; }';
            if ($dynamic instanceof T\Do_) $this->lines[] = "if !_again_$start { break; }";
        }
        $this->variables = $slots + array_map(static fn($exit)=>$exit[0],$exits) + $kept + array_diff_key($saved,$targets);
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
                $exit = $loop->stmts[array_key_last($loop->stmts) ?? 0] ?? null;
                $last=$catch->stmts ? end($catch->stmts) : null;
                $retry=$last instanceof T\Continue_ && !$last->num;
                // With the page, the try itself says whether it threw, whatever it does.
                $anyBody=$retry && $this->drivesPage() && !(new PhpParser\NodeFinder)->findFirst([...$loop->stmts,...array_slice($catch->stmts,0,-1)],
                    static fn($node)=>$node instanceof T\Break_ || $node instanceof T\Continue_);
                if ($anyBody || ($exit instanceof T\Break_ && !$exit->num && !$retry) ||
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
                    $exit = $rest ? end($rest) : null;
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
                $guard = $last->stmts[array_key_last($last->stmts) ?? 0] ?? null;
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
                $end = $last->stmts[array_key_last($last->stmts) ?? 0] ?? null;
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
        $this->withinBlock(function () use ($tail,$owner): void {
            foreach (array_reverse($tail) as $inner) $this->nestedStatement($inner,$owner);
        },$tail[0] ?? new T\Nop);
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
        $at = [];
        foreach ($path as $index=>$dim) {
            // Removing integer keys loses PHP's next append index during transport.
            $lastUnset = !$expr && $index===count($path)-1;
            if ($lastUnset && $dim instanceof PhpParser\Node\Scalar) {
                must($dim instanceof PhpParser\Node\Scalar\String_ && ($this->simpleKey($dim) || $target->getAttribute('noAppend')),$target,'unset string keys only');
            }
            if (!$dim) $slot .= '[]';
            else {
                $slot .= '[$args['.count($values).']]';
                if ($dim instanceof E\Variable) $at[count($values)] = $dim;
                $key = $this->value($dim);
                // Without a later append, PHP's next index is never observed.
                if ($lastUnset && !$dim instanceof PhpParser\Node\Scalar && !$target->getAttribute('noAppend')) {
                    $key = $this->invoke('stringOffset($args[0])',[$key]);
                }
                $values[] = $key;
            }
        }
        if ($expr) {
            $statement = $slot.' = $args['.count($values).'];';
            $values[] = $this->value($expr);
        } else $statement = 'unset('.$slot.');';
        // PHP reads the variables of the indexes after it has the value.
        if ($expr) foreach ($at as $i=>$dim) if ($this->writesTo($dim,$expr)) $values[$i] = $this->value($dim);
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
        $binding = '(static function(array|\ArrayAccess|null $items,array $args) { '.$statement.' return $items; })($args[0],$args)';
        // A loop's state is already a private copy. Avoid serializing the
        // whole prefix on every append. PHP assigns keys for sparse arrays.
        $state = $this->activeArraySlots[$root->name] ?? null;
        if ($expr && in_array(count($path),[2,3],true) && !in_array(null,$path,true) &&
            $state!==null && !$this->references && ($this->variables[$root->name] ?? null)===$state &&
            $values[0]===$state.'.clone()') {
            $this->appendedSlots[$state] = true;
            // The assignment immediately replaces this private accumulator.
            // Evaluate self-referential offsets or values against the old copy.
            if (!str_contains(implode(' ',array_slice($values,1)),$state)) $values[0] = $state;
            $fallback = $this->invoke($binding,$values);
            $this->lines[] = "$state = $fallback;";
            return;
        }
        if ($expr && $path===[null] && $state !== null && !$this->references &&
            ($this->variables[$root->name] ?? null)===$state) {
            $this->appendedSlots[$state] = true;
            $item = '_append_'.count($this->lines);
            if ($this->testingApi) {
                $this->lines[] = "$state.push_next(".$values[1].')?;';
                return;
            }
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
        // Every write goes to a cell that has its place outside of the block.
        $cells = $this->references+array_filter($this->variables,static fn($local)=>str_starts_with((string)$local,'_promoted_'));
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
                if (is_string($var->name) && !isset($cells[$var->name])) unset($this->variables[$var->name]);
            }
        }
        foreach ($finder->findInstanceOf($nodes,E\FuncCall::class) as $call) {
            if (called($call,['parse_str']) && ($call->args[1]->value ?? null) instanceof E\Variable &&
                is_string($call->args[1]->value->name) && !isset($cells[$call->args[1]->value->name])) unset($this->variables[$call->args[1]->value->name]);
            // These write their first argument. Without this, every iteration
            // starts again from the value before the loop.
            if (called($call,self::WRITES_FIRST) &&
                ($call->args[0]->value ?? null) instanceof E\Variable && is_string($name=$call->args[0]->value->name) &&
                !isset($cells[$name])) unset($this->variables[$name]);
        }
        foreach ($finder->findInstanceOf($nodes,T\Catch_::class) as $catch) {
            if ($catch->var && !isset($cells[$catch->var->name])) unset($this->variables[$catch->var->name]);
        }
        foreach ($finder->findInstanceOf($nodes,T\Foreach_::class) as $loop) {
            $targets = array_filter([$loop->keyVar,$loop->valueVar]);
            foreach ($finder->findInstanceOf($targets,E\Variable::class) as $target) {
                if (is_string($target->name)) unset($this->variables[$target->name]);
            }
        }
    }

    private function readOffset(string $base, string $key): string
    {
        if (!$this->calls) return $base.'.get(&'.$key.')?';
        $id = count($this->lines);
        if ($this->testingApi) {
            $this->lines[] = "let _offset_$id = $base.at(arg!($key))?;";
            return "_offset_$id";
        }
        $this->lines[] = "let _index_$id = $key;";
        $this->lines[] = "let _offset_$id = match &($base) { _object_$id @ Object(_) => {";
        $item = $this->invoke('offsetValue($args[0],$args[1])',["_object_$id.clone()","_index_$id"]);
        $this->lines[] = "$item }, other => other.get(&_index_$id)? };";
        return "_offset_$id";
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
            $offset = $this->readOffset($source,$key);
            $this->lines[] = "let $local = $offset;";
            if ($var instanceof E\List_) $this->unpackList($var,$local);
            elseif ($property) {
                $object = $this->value($var->var);
                $this->invoke('($args[0]->'.$var->name.' = $args[1])',[$object,$local]);
            } else $this->assignLocal($var->name,$local);
        }
    }

    // Batch only the leading continue guard. Stop at the first pixel that
    // enters the body, which can mutate the image before the next read.
    private function pixelGuard(T\For_ $loop, string $counter): ?array
    {
        $guard=$loop->stmts[0] ?? null;
        if (!$loop->cond[0] instanceof E\BinaryOp\Smaller || !$guard instanceof T\If_ ||
            $guard->else || $guard->elseifs || count($guard->stmts)!==1 ||
            !$guard->stmts[0] instanceof T\Continue_ || $guard->stmts[0]->num ||
            !($test=$guard->cond) instanceof E\BinaryOp\Greater || !$test->right instanceof S\Int_ ||
            !($mask=$test->left) instanceof E\BinaryOp\BitwiseAnd || !$mask->right instanceof S\Int_ ||
            !called($mask->left,['imagecolorat']) || count($mask->left->args)!==3) return null;
        [$image,$x,$y]=argsOf($mask->left,3);
        if (!$y instanceof E\Variable || $y->name!==$counter) return null;
        foreach ([$image,$x] as $input) {
            if (!$input instanceof E\Variable || !is_string($input->name) ||
                $input->name===$counter || !isset($this->variables[$input->name]) ||
                isset($this->references[$input->name])) return null;
        }
        return [$image,$x,$mask->right->value,$test->right->value];
    }

    // Recognize a pure scan whose only effects are the two coordinate
    // lists and final counters. Match the entire body, including captures.
    private function pixelGrid(array $body, int $i): ?array
    {
        $loop=$body[$i];
        $size=$loop->cond[0]->right ?? null;
        $fn=$body[$i-3]->expr->expr ?? null;
        $condition=$fn->expr ?? null;
        if (!$fn instanceof E\ArrowFunction || !$condition instanceof E\BinaryOp\Smaller ||
            !$condition->right instanceof S\Int_ || !$size instanceof E\ClassConstFetch ||
            !$size->class instanceof PhpParser\Node\Name || !$size->name instanceof Identifier ||
            !is_int($threshold=$condition->right->value) || $threshold<0 || $threshold>255) return null;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $code=$printer->prettyPrint(array_slice($body,$i-3,4));
        $names=[];
        $code=preg_replace_callback('/\$[a-zA-Z_][a-zA-Z_0-9]*/',static function ($m) use (&$names) {
            return $names[substr($m[0],1)] ??= '$v'.count($names);
        },$code);
        $bound=$printer->prettyPrintExpr($size);
        $code=str_replace([$bound,' < '.$threshold.';'],['SIZE',' < LIMIT;'],$code);
        $pattern=<<<'PHP'
$v0 = fn(int $v1, int $v2): bool => (imagecolorsforindex($v3, imagecolorat($v3, $v1, $v2))['red'] ?? 255) < LIMIT;
$v4 = [];
$v5 = [];
for ($v2 = 0; $v2 < SIZE; $v2++) {
    for ($v1 = 0; $v1 < SIZE; $v1++) {
        if ($v0($v1, $v2)) {
            $v4[] = $v1;
            $v5[] = $v2;
        }
    }
}
PHP;
        if ($pattern!==$code || substr_count($printer->prettyPrint([$loop]),$bound)!==2) return null;
        return [array_keys($names),$size,$threshold];
    }

    private function loop(T\For_|T\Foreach_|T\While_|T\Do_ $stmt, $owner): void
    {
        if ($stmt instanceof T\For_) {
            $this->countedLoop($stmt,$owner);
            return;
        }
        if ($stmt instanceof T\Foreach_) {
            $this->eachArray($stmt,$owner);
            return;
        }
        $outer = $this->variables;
        // PHP evaluates the condition at least once: what it always assigns has a value after the loop.
        if ($stmt instanceof T\While_) foreach ($this->assignedAlways($stmt->cond) as $name) if (!isset($this->references[$name])) $outer[$name] ??= 'Null';
        $this->forgetWrites($stmt);
        $start = count($this->lines);
        $this->lines[] = 'loop {';
        $this->loopBody($stmt->stmts,$outer,[],$start,$owner,dynamic:$stmt);
        $this->lines[] = '}';
    }

    private function countedLoop(T\For_ $loop, $owner): void
    {
        if (!$this->references && ($grid=$loop->getAttribute('pixelGrid'))) {
            [[$predicate,$x,$y,$image,$xs,$ys],$size,$threshold]=$grid;
            if (!isset($this->variables[$x]) && !isset($this->variables[$y]) &&
                isset($this->variables[$image],$this->variables[$predicate])) {
                $values=$this->invoke('pixelCoordinates($args[0],$args[1],$args[2])',
                    [$this->localValue($image),$this->value($size),'Int('.$threshold.')']);
                foreach ([$xs,$ys,$x,$y] as $i=>$name) {
                    $result='_coordinate_'.count($this->lines);
                    $this->lines[]="let $result = $values.get(&Int($i))?;";
                    $this->assignLocal($name,$result);
                }
                return;
            }
        }
        if (!$loop->cond) {
            // for ($i = 1; ; $i++) goes on until its body leaves it.
            $loop = clone $loop;
            $loop->cond = [new E\ConstFetch(new PhpParser\Node\Name('true'))];
        }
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
        $after = $loop->getAttribute('counterRead')===$init->var->name;
        // The initializer replaces the value that an earlier loop left.
        if ($after) unset($this->variables[$init->var->name]);
        $outer = $this->variables;
        $this->forgetWrites($loop);
        $id = count($this->lines);
        $range = $cond instanceof E\BinaryOp\Smaller ? '..' : '..=';
        if ($cond->right instanceof E\Variable) {
            $value = $this->value($cond->right);
            $limit = "_limit_$id";
            $this->lines[] = 'let Int('.$limit.') = '.$value.' else { return Err("expected integer loop bound".into()); };';
        } else $limit = $cond->right->value.'i64';
        $body=$loop->stmts;
        $guard=$this->pixelGuard($loop,$init->var->name);
        $start=count($this->lines);
        if ($guard) {
            [$image,$column,$mask,$threshold]=$guard;
            $this->lines[]='let mut _next_'.$id.' = '.$init->expr->value.'i64;';
            $this->lines[]="while _next_$id < $limit {";
            $next=$this->invoke('nextMatchingPixel(...$args)',[$this->value($image),$this->value($column),
                "Int(_next_$id)","Int($limit)","Int($mask)","Int($threshold)"]);
            $this->lines[]="let Int(_index_$id) = $next else { return Err(\"invalid pixel index\".into()); };";
            $this->lines[]="if _index_$id == $limit { break; }";
            $this->lines[]="_next_$id = _index_$id + 1;";
            array_shift($body);
        } else {
            $this->lines[] = "for _index_$id in ".$init->expr->value.'i64'.$range.$limit.' {';
        }
        $this->lines[count($this->lines)-1] .= "\nlet _counter_$id = Int(_index_$id);";
        if ($cond->right instanceof PhpParser\Node\Scalar\Int_ && ($init->expr->value < $cond->right->value ||
            ($range==='..=' && $init->expr->value===$cond->right->value)))
            $this->retainLoopAssignments($loop->stmts,$outer,[$init->var->name=>true]);
        $this->variables[$init->var->name] = "_counter_$id";
        $this->loopBody($body,$outer,[$init->var->name=>true],$start,$owner,$init->var->name);
        $this->lines[] = '}';
        if ($after) {
            // The loop has no break: it ends at the first value that fails the condition.
            $end = $range==='..' ? $limit : "($limit + 1)";
            $this->lines[] = "let _after_$id = Int($end.max(".$init->expr->value.'i64));';
            $this->variables[$init->var->name] = "_after_$id";
        }
    }

    // Marks the loops whose counter is read once they end, before it takes another value.
    private function indexLocalWrites(array $body): void
    {
        // Find both kinds of declaration before analyzing writes. A callback can be
        // assigned inside a conditional or the loop whose writes we are collecting.
        $loops=false;
        $nodes=(new PhpParser\NodeFinder)->find($body,static fn($node)=>$node instanceof T\For_ ||
            ($node instanceof E\Assign && $node->expr instanceof E\Closure));
        foreach ($nodes as $node) {
            if ($node instanceof T\For_) { $loops=true; continue; }
            if ($node->var instanceof E\Variable && is_string($node->var->name) && ($outputs=array_filter($node->expr->params,static fn($param)=>$param->byRef)))
                $this->outputClosures[$node->var->name]=$outputs;
        }
        if (!$loops) return;
        // Another function has its own variables: it is marked when its body is translated.
        $scope = new class extends PhpParser\NodeVisitorAbstract {
            public array $loops = [], $uses = [], $writes = [];
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof T\ClassLike || ($node instanceof PhpParser\Node\FunctionLike && !$node instanceof E\Closure &&
                    !($node instanceof E\ArrowFunction && !$node->params))) return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                if ($node instanceof E\Closure) {
                    foreach ($node->uses as $use) $this->uses[] = $use->var;
                    return PhpParser\NodeVisitor::DONT_TRAVERSE_CHILDREN;
                }
                if ($node instanceof T\For_) $this->loops[] = $node;
                if ($node instanceof E\Assign) $this->writes[] = $node->var;
                if ($node instanceof T\Foreach_) array_push($this->writes,$node->keyVar,$node->valueVar);
                if ($node instanceof T\Catch_) $this->writes[] = $node->var;
                if ($node instanceof E\Variable) $this->uses[] = $node;
                return null;
            }
        };
        (new PhpParser\NodeTraverser($scope))->traverse($body);
        foreach ($scope->loops as $loop) {
            $counter = $loop->init[0]->var ?? null;
            if (!$counter instanceof E\Variable || !is_string($counter->name) || $loop->getEndFilePos()<0) continue;
            $next = null;
            foreach ($scope->uses as $use)
                if ($use->name===$counter->name && $use->getStartFilePos()>$loop->getEndFilePos() &&
                    (!$next || $use->getStartFilePos()<$next->getStartFilePos())) $next = $use;
            if ($next && !in_array($next,$scope->writes,true)) $loop->setAttribute('counterRead',$counter->name);
        }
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
        if (!$owner && $this->drivesPage()) {
            $this->pageTry($stmt);
            return;
        }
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
        // A browser action may suspend. Retain the active page through
        // cleanup and resume the original error or panic afterwards.
        $async=$this->browser && !$owner && $stmt->finally && !$stmt->catches && !$exports;
        if ($stmt->finally) {
            $type = $exports ? '[Value; '.count($exports).']' : '()';
            $this->lines[] = $async ? "let _outcome_$id = catch_case(async {"
                : "let _outcome_$id = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<$type> {";
        }
        $tryBody = $this->functionBody($stmt->stmts);
        $return = $owner && !$stmt->finally && $stmt->catches && end($tryBody) instanceof T\Return_
            ? array_pop($tryBody) : null;
        if ($stmt->catches) {
            $type = $return ? 'Value' : '()';
            // PHP destroys the generator of a foreach that an exception leaves behind.
            $mark = (new PhpParser\NodeFinder)->findFirstInstanceOf($stmt->stmts,T\Foreach_::class) ?
                $this->invoke('Registry::iterations()',[]) : null;
            $this->lines[] = "let _attempt_$id = (|| -> Result<$type> {";
        }
        ++$this->tries;
        foreach ($tryBody as $inner) {
            if ($async) $this->nestedStatement($inner,$owner);
            else $this->statement($inner);
        }
        --$this->tries;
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
            if ($mark) $this->invoke('Registry::leaveIterations($args[0])',[$mark]);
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
            $this->lines[] = $exports ? 'Ok(['.implode(',',$returned).']) }));' : ($async ? 'Ok(()) }).await;' : 'Ok(()) }));');
            foreach ($stmt->finally->stmts as $inner) {
                if ($async) $this->nestedStatement($inner,$owner);
                else $this->statement($inner);
            }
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
            // A page is no value that Rust keeps from one turn to the next.
            if ($this->drivesPage() && $this->givesPage($stmt->expr->expr,$this->pageNames())) continue;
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

    // Materialize a plain string projection in one round trip. Keep conversion
    // inside the loop so iterators and __toString() run in the original order.
    private function appendStrings(T\Foreach_ $loop): bool
    {
        if ($loop->keyVar || $this->references || !$loop->expr instanceof E\MethodCall ||
            !$loop->valueVar instanceof E\Variable || !is_string($item=$loop->valueVar->name) ||
            isset($this->variables[$item]) || count($loop->stmts)!==1 ||
            !$loop->stmts[0] instanceof T\Expression || !($set=$loop->stmts[0]->expr) instanceof E\Assign ||
            !$set->var instanceof E\ArrayDimFetch || $set->var->dim!==null ||
            !$set->var->var instanceof E\Variable || !is_string($name=$set->var->var->name) ||
            !isset($this->variables[$name]) || !$set->expr instanceof E\Cast\String_ ||
            !$set->expr->expr instanceof E\Variable || $set->expr->expr->name!==$item) return false;
        $source=$this->value($loop->expr);
        $result=$this->invoke('(static function(iterable $source, $items) { foreach ($source as $item) { $items[] = (string)$item; } return $items; })($args[0],$args[1])',
            [$source,$this->localValue($name)]);
        $this->assignLocal($name,$result);
        return true;
    }

    private function joinTokenText(T\Foreach_ $loop): bool
    {
        if (!called($loop->expr,['token_get_all']) || count($loop->expr->args)!==1 ||
            $loop->keyVar || !$loop->valueVar instanceof E\Variable || !is_string($token=$loop->valueVar->name) ||
            isset($this->variables[$token]) || isset($this->references[$token]) ||
            count($loop->stmts)!==2 || !($guard=$loop->stmts[0]) instanceof T\If_ ||
            $guard->else || $guard->elseifs || count($guard->stmts)!==1 ||
            !$guard->stmts[0] instanceof T\Continue_ || $guard->stmts[0]->num ||
            !$loop->stmts[1] instanceof T\Expression || !($append=$loop->stmts[1]->expr) instanceof E\AssignOp\Concat ||
            !$append->var instanceof E\Variable || !is_string($name=$append->var->name) ||
            !isset($this->variables[$name]) || isset($this->references[$name])) return false;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $v='$'.$token;
        if ($printer->prettyPrintExpr($guard->cond)!=="is_array($v) && in_array({$v}[0], [T_COMMENT, T_DOC_COMMENT], true)" ||
            $printer->prettyPrintExpr($append->expr)!=="is_array($v) ? {$v}[1] : $v") return false;
        [$input]=argsOf($loop->expr,1);
        $text=$this->invoke('uncommentedTokens($args[0])',[$this->value($input)]);
        $this->assignLocal($name,$this->invoke('($args[0] . $args[1])',[$this->localValue($name),$text]));
        return true;
    }

    // A literal PHP token must be a contiguous substring of its source.
    // Prefilter at the file iterator, leaving the full token checks in Rust.
    private function requiredTokenText(T\Foreach_ $loop): ?string
    {
        $scan=$loop->expr;
        if (!$scan instanceof E\StaticCall || !$scan->class instanceof PhpParser\Node\Name ||
            !$scan->name instanceof Identifier || count($inspector=projectNames('source_inspector'))!==5 || (string)$scan->name!==$inspector[1] ||
            ($this->imports[strtolower((string)$scan->class)] ?? null)!==$inspector[0] ||
            !$loop->keyVar instanceof E\Variable || !$loop->valueVar instanceof E\Variable ||
            count($loop->stmts)!==3 || !($for=$loop->stmts[2]) instanceof T\For_ ||
            count($for->stmts)!==4 || !($match=$for->stmts[3]) instanceof T\If_ ||
            !$match->cond instanceof E\BinaryOp\Identical || !$match->cond->right instanceof S\String_ ||
            !preg_match('/^[A-Za-z_][A-Za-z0-9_]*$/D',$match->cond->right->value)) return null;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $code=$printer->prettyPrint([$loop]);
        // Normalize variable names, retaining aliases, to verify the complete
        // loop shape. Any other side effect or control flow disables pruning.
        $variables=[];
        $code=preg_replace_callback('/\$[a-zA-Z_][a-zA-Z_0-9]*/',static function ($m) use (&$variables) {
            return $variables[$m[0]] ??= '$v'.count($variables);
        },$code);
        $code=str_replace([(string)$scan->class.'::',"'".$match->cond->right->value."'"],['Inspector::',"'literal'"],$code);
        $pattern=<<<PHP
foreach (Inspector::{$inspector[1]}(app_path()) as \$v0 => \$v1) {
    \$v2 = token_get_all(\$v1);
    \$v3 = count(\$v2);
    for (\$v4 = 0; \$v4 < \$v3 - 1; \$v4++) {
        if (!is_array(\$v2[\$v4]) || \$v2[\$v4][0] !== T_NEW) {
            continue;
        }
        \$v5 = Inspector::{$inspector[2]}(\$v2, \$v4 + 1);
        if (\$v5 === null || !is_array(\$v2[\$v5]) || \$v2[\$v5][0] !== T_STRING) {
            continue;
        }
        if (\$v2[\$v5][1] === 'literal') {
            \$v6[] = Inspector::{$inspector[3]}(\$v0);
        }
    }
}
PHP;
        if ($code!==$pattern) return null;
        foreach (array_slice(array_keys($variables),0,6) as $key) {
            $name=substr($key,1);
            if (isset($this->variables[$name]) || isset($this->references[$name])) return null;
        }
        return $match->cond->right->value;
    }

    // Index a row once across a Cartesian product when the only write is
    // guarded by isset on that same row and cannot insert a new row key.
    private function guardedRow(T\Foreach_ $loop): ?array
    {
        if ($this->references || $loop->keyVar || count($loop->stmts)!==1 ||
            !($inner=$loop->stmts[0]) instanceof T\Foreach_ || $inner->keyVar || $inner->byRef ||
            count($inner->stmts)!==2 || !($key=$inner->stmts[0]->expr ?? null) instanceof E\Assign ||
            !($guard=$inner->stmts[1]) instanceof T\If_ || $guard->else || $guard->elseifs ||
            !$guard->cond instanceof E\Isset_ || count($guard->cond->vars)!==1 ||
            count($guard->stmts)!==1 || !($write=$guard->stmts[0]->expr ?? null) instanceof E\Assign ||
            !$write->var instanceof E\ArrayDimFetch || !$write->expr instanceof E\ConstFetch ||
            strtolower((string)$write->expr->name)!=='true') return null;
        $fetch=$guard->cond->vars[0];
        if (!$fetch instanceof E\ArrayDimFetch || !$fetch->var instanceof E\ArrayDimFetch ||
            !$write->var->var instanceof E\ArrayDimFetch || !$write->var->var->var instanceof E\ArrayDimFetch) return null;
        $vars=[$fetch->var->var,$fetch->var->dim,$fetch->dim,$loop->valueVar,$inner->valueVar,$write->var->dim];
        foreach ($vars as $var) if (!$var instanceof E\Variable || !is_string($var->name)) return null;
        $names=array_map(static fn($v)=>$v->name,$vars);
        [$root,$row,$column]=$names;
        if (count(array_unique($names))!==count($names) || !isset($this->activeArraySlots[$root],$this->variables[$row]) ||
            $this->activeArraySlots[$root]!==($this->variables[$root] ?? null) ||
            !$key->var instanceof E\Variable || $key->var->name!==$column) return null;
        $printer=new PhpParser\PrettyPrinter\Standard;
        if ($printer->prettyPrintExpr($fetch)!==$printer->prettyPrintExpr($write->var->var)) return null;
        $finder=new PhpParser\NodeFinder;
        if ($finder->findFirst([$key->expr,$inner->expr],static fn($n)=>
            ($n instanceof E\Variable && (!is_string($n->name) || in_array($n->name,[$root,$row],true))) ||
            $n instanceof E\Assign || $n instanceof E\AssignRef || $n instanceof E\AssignOp ||
            $n instanceof E\PreInc || $n instanceof E\PostInc || $n instanceof E\PreDec || $n instanceof E\PostDec)) return null;
        $index='_row_index_'.count($this->lines);
        // Keep this helper local so batches without indexed loops retain
        // their exact runtime and can reuse their compiled artifacts.
        $this->lines[]="let $index = {";
        $this->lines[]=<<<'RUST'
// A guarded third-level write cannot change membership of this row.
// Fall back to the normal PHP-compatible lookup for any ambiguous key.
fn row_index(root: &Value, outer: &Value) -> Option<std::collections::HashSet<Vec<u8>>> {
    if !outer.plain_offset() {
        return None;
    }
    let Array(entries) = root.plain_entry(outer)? else {
        return None;
    };
    if entries.len() < 24 {
        return None;
    }
    entries
        .iter()
        .map(|(key, value)| match (key, value) {
            (Text(bytes), Array(_)) if key.plain_offset() => Some(bytes.clone()),
            _ => None,
        })
        .collect()
}
RUST;
        $this->lines[]='row_index(&'.$this->variables[$root].', &'.$this->localValue($row).') };';
        return [$guard->cond,$index];
    }

    // Keep an exact, side-effect-free file listing beside its PHP iterator.
    // The enclosing helper returns only the paths, never the iterator locals.
    private function fileListing(array $body): ?array
    {
        if (count($body)!==3 || !($loop=$body[1] ?? null) instanceof T\Foreach_ ||
            !$loop->expr instanceof E\New_ || !$loop->expr->class instanceof PhpParser\Node\Name ||
            (string)$loop->expr->class!=='RecursiveIteratorIterator' || count($loop->stmts)!==4 ||
            !($filter=$loop->stmts[2]) instanceof T\If_) return null;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $excluded=[];
        $parts=[$filter->cond];
        while ($parts) {
            $part=array_pop($parts);
            if ($part instanceof E\BinaryOp\BooleanOr) {
                $parts[]=$part->right;
                $parts[]=$part->left;
                continue;
            }
            if (!called($part,['str_contains']) || count($part->args)!==2 ||
                !$part->args[1]->value instanceof S\String_) return null;
            $excluded[]=$part->args[1]->value->value;
        }
        $names=[];
        $code=preg_replace_callback('/\$[a-zA-Z_][a-zA-Z_0-9]*/',static function ($m) use (&$names) {
            return $names[substr($m[0],1)] ??= '$v'.count($names);
        },$printer->prettyPrint($body));
        $parts=array_map(static fn($v)=>'str_contains($v2, '.var_export($v,true).')',$excluded);
        $pattern=<<<'PHP'
$v0 = [];
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator(base_path())) as $v1) {
    if (!$v1->isFile() || $v1->getExtension() !== 'php') {
        continue;
    }
    $v2 = $v1->getPathname();
    if (FILTER) {
        continue;
    }
    $v0[] = $v2;
}
return $v0;
PHP;
        if ($code!==str_replace('FILTER',implode(' || ',$parts),$pattern)) return null;
        return [array_key_first($names),$excluded];
    }

    // A three-argument preg_match_all produces arrays of strings. When the
    // next loop only uses the transformed string, replace the whole capture
    // column in one call. Leave the original capture variable untouched.
    private function projectCaptures(T\Foreach_ $outer): T\Foreach_
    {
        if (count($outer->stmts)!==2 || !$outer->stmts[0] instanceof T\Expression ||
            !called($match=$outer->stmts[0]->expr,['preg_match_all']) || count($match->args)!==3 ||
            !($matches=$match->args[2]->value) instanceof E\Variable || !is_string($matches->name) ||
            !($loop=$outer->stmts[1]) instanceof T\Foreach_ || $loop->byRef || $loop->keyVar ||
            !$loop->expr instanceof E\ArrayDimFetch || !$loop->expr->dim instanceof S\Int_ ||
            !$loop->expr->var instanceof E\Variable || $loop->expr->var->name!==$matches->name ||
            !$loop->valueVar instanceof E\Variable || !is_string($raw=$loop->valueVar->name) ||
            count($loop->stmts)<2 || !$loop->stmts[0] instanceof T\Expression ||
            !($set=$loop->stmts[0]->expr) instanceof E\Assign ||
            !$set->var instanceof E\Variable || !is_string($name=$set->var->name) ||
            count(array_unique([$matches->name,$raw,$name]))!==3 ||
            isset($this->variables[$raw]) || isset($this->variables[$name]) ||
            isset($this->references[$raw]) || isset($this->references[$name]) ||
            !$set->expr instanceof E\Cast\String_ ||
            !called($replace=$set->expr->expr,['preg_replace']) || count($replace->args)!==3) return $outer;
        [$pattern,$replacement,$subject]=argsOf($replace,3);
        if (!$pattern instanceof S\String_ || !$replacement instanceof S\String_ ||
            !$subject instanceof E\Variable || $subject->name!==$raw) return $outer;
        $tail=array_slice($loop->stmts,1);
        if ((new PhpParser\NodeFinder)->findFirst($tail,static fn($node)=>
            $node instanceof T\Break_ || $node instanceof T\Return_ || $node instanceof E\Throw_ ||
            $node instanceof E\Exit_ || ($node instanceof E\Variable && $node->name===$raw) ||
            ($node instanceof E\FuncCall && !called($node,['array_values','array_filter','explode',
                'count','in_array','file_exists','str_replace'])))) return $outer;
        $copy=clone $loop;
        $copy->setAttribute('captureProjection',[$pattern,$replacement]);
        $copy->valueVar=$set->var;
        $copy->stmts=$tail;
        $result=clone $outer;
        $result->stmts[1]=$copy;
        return $result;
    }

    // Evaluate the leading file guard lazily where the directory iterator lives.
    // The rest of the body, including every assertion, stays in Rust.
    private function filteredFiles(T\Foreach_ $loop): ?T\Foreach_
    {
        if ($loop->keyVar || !$loop->valueVar instanceof E\Variable ||
            !is_string($item=$loop->valueVar->name) || isset($this->variables[$item]) ||
            isset($this->references[$item]) || count($loop->stmts)<2) return null;
        $first=$loop->stmts[0];
        $read=$first instanceof T\Expression && $first->expr instanceof E\Assign;
        $guard=$loop->stmts[(int)$read];
        if (!$guard instanceof T\If_ || $guard->else || $guard->elseifs || count($guard->stmts)!==1 ||
            !$guard->stmts[0] instanceof T\Continue_ || $guard->stmts[0]->num) return null;
        $result=clone $loop;
        if (!$read) {
            $expr=$guard->cond;
            if (!$expr instanceof E\BinaryOp\BooleanOr ||
                !$expr->right instanceof E\BinaryOp\NotIdentical ||
                !$expr->right->right instanceof S\String_) return null;
            foreach (['isDir'=>$expr->left,'getExtension'=>$expr->right->left] as $method=>$call) {
                if (!$call instanceof E\MethodCall || !$call->name instanceof Identifier ||
                    (string)$call->name!==$method || $call->args ||
                    !$call->var instanceof E\Variable || $call->var->name!==$item) return null;
            }
            $filter=$this->invoke('filesWithExtension($args[0],$args[1])',
                [$this->value($loop->expr),$this->value($expr->right->right)]);
        } else {
            $set=$first->expr;
            if (!$set->var instanceof E\Variable || !is_string($source=$set->var->name) ||
                $source===$item || isset($this->variables[$source]) || isset($this->references[$source]) ||
                !called($set->expr,['file_get_contents']) || count($set->expr->args)!==1 ||
                !($arg=argsOf($set->expr,1)[0]) instanceof E\Variable || $arg->name!==$item ||
                !$loop->expr instanceof E\FuncCall || !$loop->expr->name instanceof PhpParser\Node\Name ||
                !$loop->expr->name->isUnqualified()) return null;
            $fn=$this->helpers[(string)$loop->expr->name][0] ?? null;
            if (!$fn instanceof T\Function_ || !$this->fileListing($fn->stmts)) return null;
            $todo=[$guard->cond];
            $literals=[];
            while ($todo) {
                $part=array_pop($todo);
                if ($part instanceof E\BinaryOp\BooleanAnd) {
                    $todo[]=$part->right;
                    $todo[]=$part->left;
                    continue;
                }
                if (!$part instanceof E\BooleanNot || !called($part->expr,['str_contains']) ||
                    count($part->expr->args)!==2) return null;
                [$haystack,$literal]=argsOf($part->expr,2);
                if (!$haystack instanceof E\Variable || $haystack->name!==$source ||
                    !$literal instanceof S\String_) return null;
                $literals[]=new PhpParser\Node\ArrayItem($literal);
            }
            $filter=$this->invoke('matchingSources($args[0],$args[1])',
                [$this->value($loop->expr),$this->value(new E\Array_($literals))]);
            $result->keyVar=$loop->valueVar;
            $result->valueVar=$set->var;
        }
        $result->expr=new E\Variable('@files',['rustReceiver'=>$filter]);
        $result->stmts=array_slice($loop->stmts,1+(int)$read);
        return $result;
    }

    // Token arrays can dwarf the source file. Project a read-only inspector
    // scan to its output lists. No assertions, test context or arbitrary calls
    // are accepted in the projection. Unrecognized syntax uses normal lowering.
    private function tokenProjection(T\Foreach_ $loop): bool
    {
        $scan=$loop->expr;
        if ($this->references || !$scan instanceof E\StaticCall ||
            !$scan->class instanceof PhpParser\Node\Name || !$scan->name instanceof Identifier ||
            count($inspector=projectNames('source_inspector'))!==5 || (string)$scan->name!==$inspector[1] ||
            ($this->imports[strtolower((string)$scan->class)] ?? null)!==$inspector[0] ||
            !$loop->keyVar instanceof E\Variable || !$loop->valueVar instanceof E\Variable ||
            isset($this->variables[$loop->keyVar->name]) || isset($this->variables[$loop->valueVar->name])) return false;
        $finder=new PhpParser\NodeFinder;
        if (!$finder->findFirst($loop->stmts,static fn($node)=>called($node,['token_get_all']))) return false;
        $inputs=$outputs=[];
        $copy=clone $loop;
        $copy->expr=new E\Variable('__files');
        $copy=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$copy])[0];
        $allowed=['Stmt_Expression','Stmt_For','Stmt_If','Stmt_Continue','Stmt_Break',
            'Expr_Assign','Expr_PostInc','Expr_PostDec','Expr_ArrayDimFetch','Expr_BooleanNot','Expr_Array','Expr_List',
            'Expr_BinaryOp_Smaller','Expr_BinaryOp_Minus','Expr_BinaryOp_BooleanOr','Expr_BinaryOp_NotIdentical',
            'Expr_BinaryOp_Plus','Expr_BinaryOp_Identical','Expr_BinaryOp_Greater','Expr_BinaryOp_BooleanAnd',
            'Name','Identifier','Scalar_String','Scalar_Int','Scalar_InterpolatedString','InterpolatedStringPart'];
        foreach ($finder->find($copy->stmts,static fn($node)=>true) as $node) {
            if ($node instanceof E\Variable) {
                if (!is_string($node->name) || !preg_match('/^[a-z][a-zA-Z0-9_]*$/D',$node->name) ||
                    $node->name==='this') return false;
                if (isset($this->variables[$node->name])) $inputs[$node->name]=true;
            } elseif ($node instanceof E\Assign || $node instanceof E\PostDec || $node instanceof E\PostInc) {
                foreach ($finder->findInstanceOf([$node->var],E\Variable::class) as $var) {
                    if (!is_string($var->name)) return false;
                    if (!isset($this->variables[$var->name])) continue;
                    if (!$node instanceof E\Assign || !$node->var instanceof E\ArrayDimFetch ||
                        $node->var->dim || $node->var->var!==$var) return false;
                    $outputs[$var->name]=true;
                }
            } elseif ($node instanceof E\StaticCall) {
                if (!$node->class instanceof PhpParser\Node\Name || (string)$node->class!==(string)$scan->class ||
                    !$node->name instanceof Identifier || !in_array((string)$node->name,
                        array_slice($inspector,2),true)) return false;
                $node->class=new PhpParser\Node\Name\FullyQualified($inspector[0]);
            } elseif ($node instanceof E\FuncCall) {
                if (!called($node,['token_get_all','count','is_array','in_array','trim','str_contains','explode','strlen','str_ends_with']) ||
                    isset($this->helpers[(string)$node->name])) return false;
                $node->name=new PhpParser\Node\Name\FullyQualified((string)$node->name);
            } elseif ($node instanceof E\ConstFetch) {
                $name=(string)$node->name;
                if (isset($this->constants[$name]) || !in_array($name,['true','false','null','T_WHITESPACE','T_CONSTANT_ENCAPSED_STRING',
                    'T_OBJECT_OPERATOR','T_STRING','T_COMMENT','T_DOC_COMMENT'],true)) return false;
            } elseif ($node instanceof PhpParser\Node\Arg || $node instanceof PhpParser\Node\ArrayItem) {
                if ($node->byRef || $node->unpack) return false;
            } elseif (!in_array($node->getType(),$allowed,true)) return false;
        }
        if (count($outputs)!==1) return false;
        $out=array_key_first($outputs);
        $args=[$this->value($scan)];
        $params=['$__files'];
        foreach (array_keys($inputs) as $name) {
            $params[]='$'.$name;
            $args[]=$this->localValue($name);
        }
        $code=(new PhpParser\PrettyPrinter\Standard)->prettyPrint([$copy]);
        $result=$this->invoke('(static function('.implode(',',$params).') { '.$code.' return $'.$out.'; })(...$args)',$args);
        $this->assignLocal($out,$result);
        return true;
    }

    // Fuse a source-map producer with its only consumer. Sending the map
    // through the bridge on each insertion makes a tree scan quadratic.
    private function sourceMatches(T\Foreach_ $loop): bool
    {
        $call=$loop->expr;
        if (!$call instanceof E\FuncCall || !$call->name instanceof PhpParser\Node\Name ||
            !$call->name->isUnqualified() || $call->args || $this->references ||
            !isset($this->variables['matches'],$this->variables['pattern'],$this->variables['underPrefix']) ||
            isset($this->variables['path']) || isset($this->variables['contents'])) return false;
        $name=(string)$call->name;
        [$fn,$imports]=$this->helpers[$name] ?? [null,[]];
        if (!$fn instanceof T\Function_ || $fn->params || $fn->byRef || $fn->attrGroups ||
            !$fn->returnType instanceof Identifier || (string)$fn->returnType!=='array' || count($fn->stmts)!==3 ||
            !$fn->stmts[1] instanceof T\Foreach_ || !($roots=$fn->stmts[1]->expr) instanceof E\ConstFetch ||
            !isset($this->constants[(string)$roots->name]) ||
            array_intersect(['recursiveiteratoriterator','recursivedirectoryiterator','filesystemiterator'],array_keys($imports ?? []))) return false;
        $printer=new PhpParser\PrettyPrinter\Standard;
        $producer=<<<'PHP'
$sources = [];
foreach (ROOTS as $root) {
    $files = new RecursiveIteratorIterator(new RecursiveDirectoryIterator(base_path($root), FilesystemIterator::SKIP_DOTS));
    foreach ($files as $file) {
        if ($file->getExtension() === 'php') {
            $sources[str_replace(base_path() . '/', '', $file->getPathname())] = (string) file_get_contents($file->getPathname());
        }
    }
}
return $sources;
PHP;
        $consumer=<<<'PHP'
foreach (SOURCE() as $path => $contents) {
    if (($underPrefix === null || str_starts_with($path, $underPrefix)) && preg_match($pattern, $contents) === 1) {
        $matches[] = $path;
    }
}
PHP;
        if ($printer->prettyPrint($fn->stmts)!==str_replace('ROOTS',(string)$roots->name,$producer) ||
            $printer->prettyPrint([$loop])!==str_replace('SOURCE',$name,$consumer)) return false;
        $result=$this->invoke('matchingPhpPaths(...$args)',[$this->value($roots),$this->localValue('matches'),
            $this->localValue('pattern'),$this->localValue('underPrefix')]);
        $this->assignLocal('matches',$result);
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
        if (!$this->references && ($listing=$loop->getAttribute('fileListing'))) {
            [$destination,$excluded]=$listing;
            $this->assignLocal($destination,$this->invoke('phpSourcePaths($args[0],$args[1])',
                [$this->value($loop->expr),$this->value(new E\Array_(array_map(
                    static fn($part)=>new PhpParser\Node\ArrayItem(new S\String_($part)),$excluded)))]));
            return;
        }
        must(!$loop->byRef,$loop,'reference iteration');
        if ($this->tokenProjection($loop) || $this->sourceMatches($loop) || $this->appendStrings($loop) || $this->joinTokenText($loop) || $this->projectedIteration($loop,$owner)) return;
        if ($this->references) {
            $targets = array_filter([$loop->keyVar,$loop->valueVar]);
            foreach ((new PhpParser\NodeFinder)->findInstanceOf($targets,E\Variable::class) as $target) {
                must(is_string($target->name) && !isset($this->references[$target->name]),$target,'shared foreach target');
            }
        }
        $loop=$this->projectCaptures($loop);
        $loop=$this->filteredFiles($loop) ?? $loop;
        $required=$this->requiredTokenText($loop);
        $value = $this->value($loop->expr);
        if ($projection=$loop->getAttribute('captureProjection')) {
            $value=$this->invoke('(static function(array $values, $pattern, $replacement) { foreach ($values as $k=>$v) $values[$k]=(string)preg_replace($pattern,$replacement,$v); return $values; })(...$args)',
                [$value,$this->value($projection[0]),$this->value($projection[1])]);
        }
        if ($required!==null) {
            $value=$this->invoke('tokenCandidates($args[0],$args[1])',[$value,$this->value(new S\String_($required))]);
        }
        $indexed=$this->testingApi ? null : $this->guardedRow($loop);
        $outer = $this->variables;
        $this->forgetWrites($loop);
        $id = count($this->lines);
        $targets = [];
        foreach (['key'=>$loop->keyVar,'value'=>$loop->valueVar] as $role=>$target) {
            if (!$target || ($role==='value' && $target instanceof E\List_)) continue;
            must($target instanceof E\Variable && is_string($target->name),$loop,'loop variable');
            must(!$this->browser?->browserArgument($target),$loop,'loop shadows browser handle');
            $targets[$target->name] = true;
            $this->variables[$target->name] = '_'.$role.'_'.$id;
        }
        if ($this->testingApi) {
            foreach (['key'=>$loop->keyVar,'value'=>$loop->valueVar] as $role=>$target) {
                if ($target instanceof E\Variable) $this->rememberName("_{$role}_$id",$target->name);
            }
            // The loop goes over a copy of its own.
            $value = preg_replace('/\A(\w+)\.clone\(\)\z/','$1',$value);
            if (!preg_match('/\A(?!match\b|if\b|unsafe\b)\w/',$value)) $value = "($value)";
            $start = count($this->lines);
            $this->lines[] = $loop->keyVar ? "for (_key_$id, _value_$id) in $value.entries() {" : "for _value_$id in $value.iter() {";
        } else $start = $this->beginIteration($value,$id,!$this->calls || $loop->expr instanceof E\Array_);
        if ($loop->valueVar instanceof E\List_) {
            $before = $this->variables;
            $this->unpackList($loop->valueVar,"_value_$id");
            $targets += array_diff_assoc($this->variables,$before);
        }
        if (($loop->expr instanceof E\Array_ && $loop->expr->items &&
            !array_filter($loop->expr->items,static fn($item)=>!$item || $item->unpack)) ||
            $loop->getAttribute('nonemptyLiteral') || (called($loop->expr,['range']) && count($loop->expr->args)===2))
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
        if ($indexed) $indexed[0]->setAttribute('rowIndex',$indexed[1]);
        try {
            $this->loopBody($loop->stmts,$outer,$targets,$start,$owner);
        } finally {
            if ($indexed) $indexed[0]->setAttribute('rowIndex',null);
        }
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
            if ($i>0 && $stmt instanceof T\Foreach_ && $stmt->expr instanceof E\Variable &&
                ($prior=$body[$i-1]->expr ?? null) instanceof E\Assign && $prior->var instanceof E\Variable &&
                $prior->var->name===$stmt->expr->name && $prior->expr instanceof E\Array_ && $prior->expr->items &&
                !array_filter($prior->expr->items,static fn($item)=>!$item || $item->unpack) &&
                !(new PhpParser\NodeFinder)->findFirstInstanceOf($stmt->stmts,T\Unset_::class)) {
                $stmt=clone $stmt;
                $stmt->setAttribute('nonemptyLiteral',true);
                $body[$i]=$stmt;
            }
            if ($stmt instanceof T\Unset_ && count($stmt->vars)===1 &&
                ($target=$stmt->vars[0]) instanceof E\ArrayDimFetch && $target->var instanceof E\Variable &&
                (($target->dim instanceof PhpParser\Node\Scalar\String_ && ctype_digit($target->dim->value)) ||
                 ($target->dim && !$target->dim instanceof PhpParser\Node\Scalar)) &&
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
        $body=$this->measuredRuns($body);
        $this->deferCommands($body);
        if ($listing=$this->fileListing($body)) {
            $body[1]=clone $body[1];
            $body[1]->setAttribute('fileListing',$listing);
        }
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
            if ($i>=3 && $loop instanceof T\For_ && ($grid=$this->pixelGrid($body,$i))) {
                $body[$i]=clone $loop;
                $body[$i]->setAttribute('pixelGrid',$grid);
            }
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
            return $this->invoke('(throw new \\TypeError("never-returning function must not implicitly return"))',[]);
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
            $this->assumeTrue($stmt->cond);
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
        if ($this->drivesPage() && ($kept=$this->keptClosure($callback))!==null) return $kept;
        $before = $this->prefersRust() ? $this->state() : null;
        $copy = $before ? $this->cloned($callback) : null;
        if (($native=$this->nativeClosure($callback))!==null) {
            if (!$before || (!self::hasStatements($copy) && RustSteps::expresses(...$this->nativePhp))) return $native;
            // The statements of a test are of Rust, with its variables: PHP calls the closure.
            $after = $this->state();
            $this->restore($before);
            $rust = $this->attempt(fn()=>$this->rustCallback($copy,$ignoreExpectationResult,$outputParameters));
            if ($rust===null) $this->restore($after);
            return $rust ?? $native;
        }
        return $this->rustCallback($callback,$ignoreExpectationResult,$outputParameters);
    }

    // Whether it, or a closure in it, does more than one thing. once() is about the function of PHP
    // that calls it, so that one stays there.
    private static function hasStatements(E\ArrowFunction|E\Closure $callback): bool
    {
        $finder = new PhpParser\NodeFinder;
        return !$finder->findFirst([$callback],static fn($node)=>$node instanceof E\FuncCall && called($node,['once'])) && $finder->findFirst([$callback],static fn($node)=>$node instanceof E\Closure &&
            (count($node->stmts)>1 || ($node->stmts && !$node->stmts[0] instanceof T\Return_ && !$node->stmts[0] instanceof T\Expression)))!==null;
    }

    private function rustCallback(E\ArrowFunction|E\Closure $callback, bool $ignoreExpectationResult, bool $outputParameters): string
    {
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
        foreach (array_keys($captures) as $var) {
            if (isset($this->fixtureReceivers['$'.$var]) && (new PhpParser\NodeFinder)->findFirst([$callback],static fn($node)=>$node instanceof E\Variable && $node->name===$var))
                $this->fixtureReceivers['held:$'.$var] = true;
        }
        $parameters = $arguments = $outputs = [];
        $name = '_callback_'.count($this->lines);
        $this->lines[] = "let $name = {";
        $inner = [];
        foreach ($captures as $var=>$id) {
            $local = (isset($shared[$var]) && str_starts_with($id,'_promoted_') ? '_promoted_' : '_capture_').count($this->lines);
            $value = isset($shared[$var]) ? $id.'.clone()' : $this->localValue($var);
            $this->lines[] = "let $local = $value;";
            if ($this->testingApi && is_string($var)) $this->rememberName($local,$var);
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
                    $this->lines[] = "let $slot = Shared::new($initial);";
                    $shared[$key] = $this->variables[$key] = $slot;
                }
            }
        }
        $this->lines[] = 'let _checks = _checks.clone();';
        // A callback of each() ends before the step does, so no request can find Rust waiting for the browser.
        $now = $callback->getAttribute('runsNow') ? BrowserCompiler::NOW : '';
        $this->lines[] = $this->testingApi ? "app.register({$now}move |app, args| {" : "app.register({$now}move |app, _args| {\nlet _ = &app;";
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
            // Laravel reads the declared type of some callbacks, such as reportable(fn(Throwable $e)).
            if ($prefix==='' && $param->type) $prefix = $this->typeSignature($param->type).' ';
            $parameters[] = $prefix.$arg.$default;
            $arguments[] = $arg;
            // The PHP signature of the wrapper below already checked the declared type.
            $value = $this->testingApi ? "args.value($i)" : '_args.get('.$i.').ok_or("missing callback argument")?.clone()';
            $local = ($param->byRef ? '_promoted_' : '_arg_').count($this->lines);
            if ($this->testingApi) $this->rememberName($local,$param->var->name);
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
            if (!$callback->returnType || ($ignoreExpectationResult && $callback->returnType instanceof PhpParser\Node\Name &&
                $this->name($callback->returnType,true)==='\Pest\Expectation')) {
                $base = $expr;
                while ($base instanceof E\MethodCall || $base instanceof E\PropertyFetch) $base = $base->var;
                if (called($base,['expect']) && ($ignoreExpectationResult ||
                    ($expr instanceof E\MethodCall && $expr->name instanceof Identifier && (string)$expr->name==='toBe' &&
                     $expr->var===$base && ($subject=$base->args[0]->value ?? null) instanceof E\StaticCall &&
                     $subject->class instanceof PhpParser\Node\Name && (string)$subject->class==='Artisan'))) {
                    $this->statement(new T\Expression($expr));
                    $guarded='Null';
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
            if ($this->testingApi) {
                foreach ($outputs as $index=>$arg) $arguments[$index]="sharedValue($arg)";
                $target='$callback';
                while (in_array($target,array_map(static fn($param)=>'$'.$param->var->name,$callback->params),true)) $target.='_';
                return $this->invoke("(static fn($target) => static fn(".implode(',',$parameters).") => $target(".implode(',',$arguments).'))($args[0])',[$name]);
            }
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
