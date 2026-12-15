<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Identifier};

trait UnitControl
{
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

    private function commandCheck($expr): bool
    {
        if (!$expr instanceof E\MethodCall || !$expr->name instanceof Identifier) return false;
        $method = (string)$expr->name;
        if (!in_array($method,['assertOk','assertSuccessful','assertFailed','assertExitCode','assertNotExitCode'],true)) return false;
        $base = $expr->var;
        $outputs = [];
        while ($base instanceof E\MethodCall && $base->name instanceof Identifier &&
            in_array((string)$base->name,['expectsOutput','expectsOutputToContain','doesntExpectOutput','doesntExpectOutputToContain'],true)) {
            array_unshift($outputs,$base);
            $base = $base->var;
        }
        $direct = $base instanceof E\MethodCall && $base->name instanceof Identifier && (string)$base->name==='artisan' &&
            (($base->var instanceof E\Variable && $base->var->name==='this') || (called($base->var,['test']) && !$base->var->args));
        // Status helpers are ambiguous on HTTP responses. The adapter checks PendingCommand at runtime.
        if (!$direct && !in_array($method,['assertExitCode','assertNotExitCode'],true)) return false;
        $pending = $this->invoke('pendingCommand($args[0])',[$this->value($base)]);
        foreach ($outputs as $output) {
            [$message] = argsOf($output,1);
            $pending = $this->invoke('$args[0]->'.$output->name.'($args[1])',[$pending,$this->value($message)]);
        }
        $code = 'Int(0)';
        if (in_array($method,['assertExitCode','assertNotExitCode'],true)) {
            [$expected] = argsOf($expr,1);
            must($expected instanceof PhpParser\Node\Scalar\Int_ || $expected instanceof E\ClassConstFetch,$expected,'command exit code');
            $code = $this->value($expected);
        } else argsOf($expr,0);
        $actual = $this->invoke('$args[0]->run()',[$pending]);
        $assert = in_array($method,['assertFailed','assertNotExitCode'],true) ? 'assert_ne!' : 'assert_eq!';
        $this->lines[] = $assert.'('.$actual.', '.$code.', "'.$method.' at PHP line '.$expr->getStartLine().'");';
        $this->recordCheck();
        return true;
    }

    private function selection(E\Match_ $expr): string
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
            $arms[] = 'if '.implode(' || ',$tests).' '.$this->block($arm->body);
        }
        must($arms && $fallback,$expr,'match requires a default');
        $arms[] = $this->block($fallback);
        $name = '_match_'.count($this->lines);
        $this->lines[] = "let $name = ".implode(' else ',$arms).';';
        return $name;
    }

    private function branch(T\If_ $stmt): void
    {
        $saved = $this->variables;
        foreach ([$stmt,...$stmt->elseifs] as $i=>$branch) {
            $cond = $this->block($branch->cond);
            $this->lines[] = ($i ? 'else ' : '').'if ('.$cond.').truthy() {';
            foreach ($branch->stmts as $inner) $this->statement($inner);
            $this->lines[] = '}';
            $this->variables = $saved;
        }
        if ($stmt->else) {
            $this->lines[] = 'else {';
            foreach ($stmt->else->stmts as $inner) $this->statement($inner);
            $this->lines[] = '}';
            $this->variables = $saved;
        }
        // Do not guess which value survives a branch.
        $this->forgetWrites($stmt);
    }

    private function updateArray(E\ArrayDimFetch $target, ?E $expr): void
    {
        $path = [];
        for ($root=$target;$root instanceof E\ArrayDimFetch;$root=$root->var) array_unshift($path,$root->dim);
        must($root instanceof E\Variable && is_string($root->name),$root,'local array required');
        $values = [$this->value($root)];
        $slot = '$items';
        foreach ($path as $dim) {
            // Removing integer keys loses PHP's next append index during transport.
            if (!$expr) must($dim instanceof PhpParser\Node\Scalar\String_ && $this->simpleKey($dim),$target,'unset string keys only');
            if (!$dim) $slot .= '[]';
            else {
                $slot .= '[$args['.count($values).']]';
                $values[] = $this->value($dim);
            }
        }
        if ($expr) {
            $statement = $slot.' = $args['.count($values).'];';
            $values[] = $this->value($expr);
        } else $statement = 'unset('.$slot.');';
        $binding = '(static function(array $items,array $args) { '.$statement.' return $items; })($args[0],$args)';
        $this->variables[$root->name] = $this->invoke($binding,$values);
    }

    private function forgetWrites($stmt): void
    {
        $finder = new PhpParser\NodeFinder;
        $nodes = is_array($stmt) ? $stmt : [$stmt];
        foreach ($finder->find($nodes,static fn($n)=>$n instanceof E\Assign || $n instanceof E\AssignOp || $n instanceof T\Unset_) as $write) {
            $targets = $write instanceof T\Unset_ ? $write->vars : [$write->var];
            foreach ($finder->findInstanceOf($targets,E\Variable::class) as $var) {
                if (is_string($var->name)) unset($this->variables[$var->name]);
            }
        }
        foreach ($finder->findInstanceOf($nodes,E\FuncCall::class) as $call) {
            if (called($call,['parse_str']) && ($call->args[1]->value ?? null) instanceof E\Variable &&
                is_string($call->args[1]->value->name)) unset($this->variables[$call->args[1]->value->name]);
        }
        foreach ($finder->findInstanceOf($nodes,T\Catch_::class) as $catch) {
            if ($catch->var) unset($this->variables[$catch->var->name]);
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
                $var->var instanceof E\Variable && $var->var->name==='this';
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
            } else $this->variables[$var->name] = $local;
        }
    }

    private function countedLoop(T\For_ $loop): void
    {
        must(count($loop->init)===1 && count($loop->cond)===1 && count($loop->loop)===1,$loop,'for clauses');
        [$init,$cond,$step] = [$loop->init[0],$loop->cond[0],$loop->loop[0]];
        must($init instanceof E\Assign && $init->var instanceof E\Variable && is_string($init->var->name) &&
            $init->expr instanceof PhpParser\Node\Scalar\Int_ &&
            ($cond instanceof E\BinaryOp\Smaller || $cond instanceof E\BinaryOp\SmallerOrEqual) &&
            $cond->left instanceof E\Variable && $cond->left->name===$init->var->name &&
            ($cond->right instanceof PhpParser\Node\Scalar\Int_ || $cond->right instanceof E\Variable) &&
            ($step instanceof E\PostInc || $step instanceof E\PreInc) &&
            $step->var instanceof E\Variable && $step->var->name===$init->var->name,$loop,'for counter');
        $this->forgetWrites($loop);
        $saved = $this->variables;
        $id = count($this->lines);
        $range = $cond instanceof E\BinaryOp\Smaller ? '..' : '..=';
        if ($cond->right instanceof E\Variable) {
            $value = $this->value($cond->right);
            $limit = "_limit_$id";
            $this->lines[] = 'let Int('.$limit.') = '.$value.' else { return Err("expected integer loop bound".into()); };';
        } else $limit = $cond->right->value.'i64';
        $this->lines[] = "for _index_$id in ".$init->expr->value.'i64'.$range.$limit.' {';
        $this->lines[] = "let _counter_$id = Int(_index_$id);";
        $this->variables[$init->var->name] = "_counter_$id";
        foreach ($loop->stmts as $inner) $this->statement($inner);
        must(($this->variables[$init->var->name] ?? null)==="_counter_$id",$loop,'modified loop counter');
        $this->lines[] = '}';
        $this->variables = $saved;
    }

    private function tryFinally(T\TryCatch $stmt): void
    {
        $id = count($this->lines);
        $saved = $this->variables;
        if ($stmt->finally) {
            $this->lines[] = "let _outcome_$id = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<()> {";
        }
        if ($stmt->catches) $this->lines[] = "let _attempt_$id = (|| -> Result<()> {";
        foreach ($stmt->stmts as $inner) $this->statement($inner);
        $this->variables = $saved;
        $this->forgetWrites($stmt->stmts);
        if ($stmt->catches) {
            $this->lines[] = "Ok(()) })();";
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
                    $this->variables[$catch->var->name] = $local;
                }
                foreach ($catch->stmts as $inner) $this->statement($inner);
                $this->lines[] = '}';
                $this->variables = $outer;
            }
            $this->lines[] = 'else { return Err(error); } }';
            $this->forgetWrites($stmt->catches);
        }
        if ($stmt->finally) {
            $this->lines[] = 'Ok(()) }));';
            foreach ($stmt->finally->stmts as $inner) $this->statement($inner);
            $this->lines[] = "match _outcome_$id { Ok(result) => result?, Err(error) => std::panic::resume_unwind(error) }";
        }
    }

    private function eachArray(T\Foreach_ $loop): void
    {
        must(!$loop->byRef,$loop,'reference iteration');
        $value = $this->value($loop->expr);
        // Reject reads of values that may carry over from earlier iterations.
        $this->forgetWrites($loop);
        $saved = $this->variables;
        $id = count($this->lines);
        foreach (['key'=>$loop->keyVar,'value'=>$loop->valueVar] as $role=>$target) {
            if (!$target || ($role==='value' && $target instanceof E\List_)) continue;
            must($target instanceof E\Variable && is_string($target->name),$loop,'loop variable');
            $this->variables[$target->name] = '_'.$role.'_'.$id;
        }
        $this->lines[] = "let Array(_entries_$id) = $value else { return Err(\"expected array for foreach\".into()); };";
        $this->lines[] = "for (_key_$id, _value_$id) in _entries_$id {";
        if ($loop->valueVar instanceof E\List_) $this->unpackList($loop->valueVar,"_value_$id");
        foreach ($loop->stmts as $inner) $this->statement($inner);
        $this->lines[] = '}';
        $this->variables = $saved;
    }

    private function callback(E\ArrowFunction|E\Closure $callback): string
    {
        must(!$callback->byRef && !$callback->attrGroups,$callback,'callback signature');
        $outer = $this->variables;
        $captures = [];
        if ($callback instanceof E\Closure) {
            foreach ($callback->uses as $use) {
                must(!$use->byRef && isset($outer[$use->var->name]),$use,'reference or unavailable capture');
                $captures[$use->var->name] = $outer[$use->var->name];
            }
        } else {
            $captures = $outer;
        }
        $parameters = $arguments = [];
        $this->variables = [];
        $name = '_callback_'.count($this->lines);
        $this->lines[] = "let $name = {";
        foreach ($captures as $var=>$id) {
            $local = '_capture_'.count($this->lines);
            $this->lines[] = "let $local = $id.clone();";
            $this->variables[$var] = $local;
        }
        $this->lines[] = 'let _checks = _checks.clone();';
        $this->lines[] = 'app.register(move |app, _args| {';
        $this->lines[] = 'let _ = &app;';
        foreach ($callback->params as $i=>$param) {
            must(!$param->byRef && !$param->variadic && !$param->attrGroups,$param,'callback parameter');
            $default = '';
            if ($param->default) {
                $node = $param->default;
                if ($node instanceof E\ClassConstFetch && $node->class instanceof PhpParser\Node\Name && $node->name instanceof Identifier) {
                    $default = ' = '.$this->name($node->class).'::'.$node->name;
                } else {
                    must($this->literalValue($node),$node,'dynamic callback default');
                    $default = ' = '.(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($node);
                }
            }
            $arg = '$'.$param->var->name;
            $parameters[] = $arg.$default;
            $arguments[] = $arg;
            $value = $this->checkedType($param->type,'_args.get('.$i.').ok_or("missing callback argument")?.clone()');
            $local = '_arg_'.count($this->lines);
            $this->lines[] = "let $local = $value;";
            $this->variables[$param->var->name] = $local;
        }
        if ($callback instanceof E\Closure) {
            $stmts = $callback->stmts;
            $last = end($stmts);
            $expr = $last instanceof T\Return_ ? array_pop($stmts)->expr : null;
            foreach ($stmts as $stmt) $this->statement($stmt);
        } else {
            $expr = $callback->expr;
        }
        $value = $expr ? $this->value($expr) : 'Null';
        if ($callback->returnType instanceof Identifier && (string)$callback->returnType==='void') {
            must(!$expr,$callback,'void callback with value');
        } else $value = $this->checkedType($callback->returnType,$value);
        $this->lines[] = "Ok($value) }) };";
        $this->variables = $outer;
        // A PHP signature preserves named arguments and fills omitted defaults.
        $target = '$args[0]';
        if (in_array('$args',$arguments,true)) {
            $target = '$callback';
            while (in_array($target,$arguments,true)) $target .= '_';
        }
        $wrapper = 'static fn('.implode(',',$parameters).') => '.$target.'('.implode(',',$arguments).')';
        if ($target !== '$args[0]') $wrapper = '(static fn('.$target.') => '.$wrapper.')($args[0])';
        return $this->invoke($wrapper,[$name]);
    }
}
