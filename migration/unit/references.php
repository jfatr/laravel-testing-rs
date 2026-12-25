<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Stmt as T, Name, Identifier};

trait UnitReferences
{
    private array $callbackOutputs=[];
    private array $fixtureReceivers=[];

    private function callbackKey(E $target): ?string
    {
        if ($target instanceof E\Variable && is_string($target->name)) return '$'.$target->name;
        if ($target instanceof E\PropertyFetch && $target->var instanceof E\Variable &&
            $target->var->name==='this' && $target->name instanceof PhpParser\Node\Identifier)
            return 'this->'.$target->name;
        return null;
    }

    // (fn() => $this->protectedMethod($input))->call($service) runs in the scope of
    // the service. Rust cannot reach its protected members, so keep the closure in
    // PHP when it only holds application code and captured values.
    private function boundCall(E $x): ?string
    {
        // $notify = fn($user) => $this->notify($user); $notify->call($service,$user);
        // Nothing from the definition may change in between, so it cannot capture values.
        $kept=$x instanceof E\MethodCall && $x->var instanceof E\Variable && ($key=$this->callbackKey($x->var))!==null ?
            $this->fixtureReceivers['call:'.$key] ?? null : null;
        if ($kept && !($kept->uses ?? [])) {
            $x=clone $x;
            $x->var=$kept;
        }
        if (!$x instanceof E\MethodCall || !$x->name instanceof Identifier || (string)$x->name!=='call' ||
            $x->isFirstClassCallable() || !$x->args || !(($fn=$x->var) instanceof E\Closure || $fn instanceof E\ArrowFunction) ||
            $fn->static || $fn->byRef || $fn->attrGroups) return null;
        foreach ($x->args as $argument) if (!$argument instanceof PhpParser\Node\Arg || $argument->unpack || $argument->name) return null;
        $object=$x->args[0]->value;
        if ($object instanceof E\Variable && in_array($object->name,['this','test'],true)) return null;
        $finder=new PhpParser\NodeFinder;
        $body=$fn instanceof E\Closure ? $fn->stmts : [$fn->expr];
        $own=static fn($n)=>$n instanceof E\Variable && $n->name==='this';
        // Plain property reads already have a direct translation.
        if (!$finder->findFirst($body,static fn($n)=>
            ($n instanceof E\MethodCall && $own($n->var)) ||
            ($n instanceof E\StaticCall && $n->class instanceof Name && in_array((string)$n->class,['self','static'],true)) ||
            ($n instanceof E\Assign && $n->var instanceof E\PropertyFetch && $own($n->var->var)))) return null;
        $captured=[];
        if ($fn instanceof E\Closure) {
            foreach ($fn->uses as $use) {
                if ($use->byRef) return null;
                $captured[$use->var->name]=true;
            }
        } else {
            $inputs=array_map(static fn($p)=>$p->var->name,$fn->params);
            foreach ($finder->findInstanceOf($body,E\Variable::class) as $variable) {
                if (!is_string($variable->name)) return null;
                if ($variable->name!=='this' && !in_array($variable->name,$inputs,true) && isset($this->variables[$variable->name]))
                    $captured[$variable->name]=true;
            }
        }
        if ($kept && $captured) return null;
        foreach (array_keys($captured) as $name) if (!isset($this->variables[$name])) return null;
        foreach ($finder->find([$fn],static fn($n)=>$n instanceof E) as $n) {
            // test()->actingAs($user) only signs in. No check runs inside the closure.
            if ($n instanceof E\MethodCall && $n->name instanceof Identifier && in_array((string)$n->name,['actingAs','be'],true) &&
                called($n->var,['test']) && !$n->var->args) {
                $n->var->setAttribute('testContext',true);
                continue;
            }
            if ($n instanceof E\FuncCall && !$n->getAttribute('testContext') && (!$n->name instanceof Name || isset($this->helpers[(string)$n->name]) ||
                isset($this->helpers[strtolower((string)$n->name)]) ||
                in_array((string)$n->name,['expect','test','it','mock','spy','partialMock','func_get_args','compact','extract','get_defined_vars'],true))) return null;
            if ($n instanceof E\ConstFetch && !in_array(strtolower((string)$n->name),['true','false','null'],true) &&
                !defined((string)$n->name)) return null;
            if ($n instanceof E\StaticCall && $n->class instanceof Name && preg_match('/(^|\\\\)(Assert|Mockery)$/D',(string)$n->class)) return null;
            if ($n instanceof E\New_ && !$n->class instanceof Name) return null;
            if ($n instanceof E\Yield_ || $n instanceof E\YieldFrom || $n instanceof E\Exit_ || $n instanceof E\Eval_ || $n instanceof E\Include_) return null;
        }
        $visitor=new class($this->name(...)) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private Closure $resolve) {}
            public function enterNode(PhpParser\Node $node) {
                if ($node instanceof E\FuncCall && $node->getAttribute('testContext'))
                    return new E\FuncCall(new Name\FullyQualified('PestRustUnit\\context'));
                if ($node instanceof E\FuncCall || $node instanceof E\ConstFetch) {
                    if (!$node->name instanceof Name\FullyQualified) $node->name=new Name\FullyQualified((string)$node->name);
                    return null;
                }
                if ($node instanceof Name && !$node instanceof Name\FullyQualified && !$node->isSpecialClassName())
                    return new Name\FullyQualified(ltrim(($this->resolve)($node,true),'\\'));
                return null;
            }
        };
        $copy=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$fn]);
        $copy=(new PhpParser\NodeTraverser($visitor))->traverse($copy)[0];
        $values=array_map(fn($argument)=>$this->value($argument->value),$x->args);
        $setup='';
        foreach (array_keys($captured) as $name) {
            $setup.='$'.$name.'=$args['.count($values).']; ';
            $values[]=$this->value(new E\Variable($name));
        }
        $inputs=implode(', ',array_map(static fn($i)=>'$args['.$i.']',array_keys($x->args)));
        $code=(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($copy);
        return $this->invoke('(static function(array $args) { '.$setup.'return ('.$code.')->call('.$inputs.'); })($args)',$values);
    }

    // Artisan::command() binds its closure to the new command. Pass that command to Rust
    // as the first argument of the callback.
    private function boundCommand(E $x): ?string
    {
        if (!$x instanceof E\StaticCall || !$x->class instanceof Name || !$x->name instanceof Identifier ||
            (string)$x->name!=='command' || $this->name($x->class,true)!=='\\Illuminate\\Support\\Facades\\Artisan' ||
            count($x->args)!==2 || !($fn=$x->args[1]->value ?? null) instanceof E\Closure || $fn->static || $fn->params) return null;
        $own=static fn($n)=>$n instanceof E\Variable && $n->name==='this';
        if (!(new PhpParser\NodeFinder)->findFirst($fn->stmts,$own)) return null;
        $copy=(new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor))->traverse([$fn])[0];
        foreach ((new PhpParser\NodeFinder)->find($copy->stmts,$own) as $variable) $variable->name='boundCommand';
        $copy->params=[new PhpParser\Node\Param(new E\Variable('boundCommand'))];
        return $this->invoke('\\Illuminate\\Support\\Facades\\Artisan::command($args[0],(static function($run) { '.
            'return function() use ($run) { return $run($this); }; })(asClosure($args[1])))',
            [$this->value($x->args[0]->value),$this->value($copy)]);
    }

    // A closure may keep a reference after returning (e.g. an installed mock).
    // Pass the property of a persistent cell, not a local in the adapter.
    private function outputCall(E\FuncCall $call,array $outputs): string
    {
        return $this->outputArguments($call,$outputs,$this->value($call->name),'asClosure($args[0])');
    }

    private function outputArguments(E\FuncCall|E\MethodCall $call,array $outputs,string $receiver,string $target,array $names=[]): string
    {
        $values=[$receiver];
        $slots=[];
        foreach ($call->args as $i=>$argument) {
            must($argument instanceof PhpParser\Node\Arg && !$argument->byRef && !$argument->unpack &&
                (!$argument->name || in_array((string)$argument->name,$names,true)),$argument,'positional output call');
            $arg=$argument->value;
            $slot=($argument->name ? $argument->name.': ' : '').'$args['.($i+1).']';
            if (!isset($outputs[$argument->name ? array_search((string)$argument->name,$names,true) : $i])) {
                $values[]=$this->value($arg);
                $slots[]=$slot;
                continue;
            }
            must($arg instanceof E\Variable && is_string($name=$arg->name) &&
                (!isset($this->references[$name]) || str_starts_with($this->references[$name],'_promoted_')),$arg,'local output argument');
            if (!str_starts_with($this->variables[$name] ?? '','_promoted_')) {
                $cell=$this->invoke('(object)["value"=>$args[0]]',[isset($this->variables[$name])?$this->localValue($name):'Null']);
                $local='_promoted_'.count($this->lines);
                $this->lines[]="let $local = $cell;";
                $this->variables[$name]=$local;
            }
            $slots[]=$slot.'->value';
            $values[]=$this->variables[$name].'.clone()';
        }
        return $this->invoke($target.'('.implode(',',$slots).')',$values);
    }

    // An initialized counter shared by non-static callbacks through
    // $alias = &$this->counter must keep the original object as its owner.
    private function hookAliases(array $hook): array
    {
        foreach ($hook as $index=>$statement) {
            if (!$statement instanceof T\Expression || !$statement->expr instanceof E\AssignRef) continue;
            $link = $statement->expr;
            $field = $link->expr;
            $init = $hook[$index-1]->expr ?? null;
            must($link->var instanceof E\Variable && is_string($link->var->name) &&
                $field instanceof E\PropertyFetch && $field->var instanceof E\Variable &&
                $field->var->name==='this' && $field->name instanceof PhpParser\Node\Identifier &&
                $init instanceof E\Assign && $init->var instanceof E\PropertyFetch &&
                $init->var->var instanceof E\Variable && $init->var->var->name==='this' &&
                $init->var->name instanceof PhpParser\Node\Identifier &&
                (string)$init->var->name===(string)$field->name &&
                $init->expr instanceof PhpParser\Node\Scalar\Int_, $link,'unsupported property reference');
            $alias = $link->var->name;
            $visitor = new class($alias,$field) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private string $alias,private E\PropertyFetch $field) {}
                public function enterNode(PhpParser\Node $node) {
                    if (!$node instanceof E\Closure) return null;
                    foreach ($node->uses as $use) {
                        if ($use->var->name!==$this->alias) continue;
                        must(!$node->static && $use->byRef && count($node->uses)===1 && !$node->params,
                            $node,'complex property reference capture');
                        $copy = clone $node;
                        $copy->uses = [];
                        $replace = new class($this->alias,$this->field) extends PhpParser\NodeVisitorAbstract {
                            public function __construct(private string $alias,private E\PropertyFetch $field) {}
                            public function enterNode(PhpParser\Node $node) {
                                must(!$node instanceof PhpParser\Node\FunctionLike && !$node instanceof E\AssignRef,
                                    $node,'nested property reference');
                                return $node instanceof E\Variable && $node->name===$this->alias ? $this->field : null;
                            }
                        };
                        $copy->stmts = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$replace))->traverse($node->stmts);
                        return $copy;
                    }
                    return PhpParser\NodeTraverser::DONT_TRAVERSE_CHILDREN;
                }
            };
            $rest = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor,$visitor))->traverse(array_slice($hook,$index+1));
            must(!(new PhpParser\NodeFinder)->findFirst([...array_slice($hook,0,$index),...$rest],
                fn($node)=>$node instanceof E\Variable && $node->name===$alias),$link,'escaping property alias');
            return [...array_slice($hook,0,$index),...$rest];
        }
        return $hook;
    }

    /** Shared Rust cells in the current PHP function, indexed by local variable name. */
    private array $references = [];

    // A captured callback with reference inputs needs caller-owned cells.
    // Inline only direct invocations of a closed, stateless helper.
    private function capturedReferences(E\Closure $body,array $locals): E\Closure
    {
        foreach ($body->uses as $i=>$use) {
            $name = $use->var->name;
            $fn = $locals[$name]->expr->expr ?? null;
            if ($use->byRef || !$fn instanceof E\Closure || $fn->uses ||
                !array_filter($fn->params,static fn($p)=>$p->byRef)) continue;
            $key = '@ref_'.$name;
            $visitor = new class($name,$key) extends PhpParser\NodeVisitorAbstract {
                public function __construct(private string $name,private string $key) {}
                public function enterNode(PhpParser\Node $node) {
                    if ($node instanceof E\ArrowFunction && !$node->params && !$node->byRef && !$node->attrGroups)
                        return null;
                    if ($node instanceof PhpParser\Node\FunctionLike || $node instanceof T\Class_) {
                        must(!(new PhpParser\NodeFinder)->findFirst([$node],fn($v)=>$v instanceof E\Variable &&
                            $v->name===$this->name),$node,'nested reference helper');
                        return self::DONT_TRAVERSE_CHILDREN;
                    }
                    if ($node instanceof E\FuncCall && $node->name instanceof E\Variable &&
                        $node->name->name===$this->name && !$node->isFirstClassCallable()) {
                        $node->name = new PhpParser\Node\Name($this->key);
                    }
                    must(!$node instanceof E\Variable || $node->name!==$this->name,$node,'indirect reference helper');
                    return null;
                }
            };
            $body = clone $body;
            $body->stmts = (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor(),$visitor))->traverse($body->stmts);
            unset($body->uses[$i]);
            $this->helpers[$key] = [$fn,null,$this->strict];
        }
        return $body;
    }

    // Scan only this lexical scope. A nested closure owns its own locals.
    private function referenceNames($node): iterable
    {
        if (is_array($node)) {
            foreach ($node as $child) yield from $this->referenceNames($child);
        } elseif ($node instanceof E\Closure) {
            foreach ($node->uses as $use) {
                if ($use->byRef) yield $use->var->name;
            }
        } elseif ($node instanceof PhpParser\Node && !$node instanceof PhpParser\Node\FunctionLike && !$node instanceof T\Class_) {
            if ($node instanceof E\FuncCall && $node->name instanceof PhpParser\Node\Name &&
                isset($this->helpers[(string)$node->name])) {
                $fn = $this->helpers[(string)$node->name][0];
                foreach ($node->args as $i=>$arg) {
                    if (!$arg instanceof PhpParser\Node\Arg || !$arg->value instanceof E\Variable ||
                        !is_string($arg->value->name)) continue;
                    foreach ($fn->params as $j=>$param) {
                        if ($param->byRef && ($arg->name ? (string)$arg->name===$param->var->name : $i===$j))
                            yield $arg->value->name;
                    }
                }
            }
            if ($node instanceof E\PreDec && $node->var instanceof E\Variable && is_string($node->var->name))
                yield $node->var->name;
            if ($node instanceof E\BinaryOp\BooleanAnd || $node instanceof E\BinaryOp\BooleanOr) {
                foreach ((new PhpParser\NodeFinder)->findInstanceOf($node->right,E\PostInc::class) as $inc)
                    if ($inc->var instanceof E\Variable && is_string($inc->var->name)) yield $inc->var->name;
            }
            if ($node instanceof T\TryCatch) {
                yield from $this->tryWrites($node->stmts);
                if ($node->finally) yield from $this->tryWrites($node->finally->stmts);
            }
            // A write in a catch can outlive the Rust branch that handled
            // the exception. Keep the prior value on a successful call.
            if ($node instanceof T\Catch_) {
                if ($node->var) yield $node->var->name;
                yield from $this->tryWrites($node->stmts);
                foreach ((new PhpParser\NodeFinder)->findInstanceOf($node->stmts,E\PostInc::class) as $inc)
                    if ($inc->var instanceof E\Variable && is_string($inc->var->name)) yield $inc->var->name;
            }
            // Match output can be written inside a short-circuited Rust
            // expression and consumed after its block has gone out of scope.
            if ($node instanceof E\FuncCall && called($node,['preg_match','preg_match_all']) &&
                ($node->args[2]->value ?? null) instanceof E\Variable && is_string($node->args[2]->value->name)) {
                yield $node->args[2]->value->name;
            }
            foreach ($node->getSubNodeNames() as $key) yield from $this->referenceNames($node->$key);
        }
    }

    private function tryWrites(array $body): iterable
    {
        foreach ($body as $inner) {
            if ($inner instanceof T\Foreach_ || $inner instanceof T\If_) yield from $this->tryWrites($inner->stmts);
            if (!$inner instanceof T\Expression || !$inner->expr instanceof E\Assign) continue;
            $target = $inner->expr->var;
            if ($target instanceof E\List_) foreach ($target->items as $item)
                if ($item && $item->value instanceof E\Variable && is_string($item->value->name)) yield $item->value->name;
            while ($target instanceof E\ArrayDimFetch) $target = $target->var;
            if ($target instanceof E\Variable && is_string($target->name)) yield $target->name;
        }
    }

    private function prepareReferences(array $body, array $inherited = []): void
    {
        $this->markCounters($body);
        $this->references = $inherited;
        foreach ($this->referenceNames($body) as $name) {
            if (isset($this->references[$name])) continue;
            $slot = '_shared_'.count($this->lines);
            $initial = 'Null';
            if (isset($this->variables[$name])) {
                $initial = $this->variables[$name].'.clone()';
                $this->variables[$name] = $slot;
            }
            // Allocation alone must not make an uninitialized local available.
            $this->lines[] = "let $slot = Shared::new($initial);";
            $this->references[$name] = $slot;
        }
    }

    private function assignLocal(string $name, string $value): void
    {
        if (str_starts_with($this->variables[$name] ?? '','_promoted_')) {
            $this->invoke('$args[0]->value = $args[1]',[$this->variables[$name].'.clone()',$value]);
            return;
        }
        if (isset($this->references[$name])) {
            $slot = $this->references[$name];
            $this->lines[] = "$slot.replace($value);";
            $value = $slot;
        }
        $this->variables[$name] = $value;
        $this->rememberName($value,$name);
    }

    private function localValue(string $name): string
    {
        $local = $this->variables[$name];
        if (str_starts_with($local,'_promoted_')) return $this->invoke('$args[0]->value',[$local.'.clone()']);
        if (($this->references[$name] ?? null) !== $local) return $local.'.clone()';
        // End the borrow before the next PHP call can re-enter a callback.
        $temp = '_snapshot_'.count($this->lines);
        $this->lines[] = "let $temp = $local.borrow().clone();";
        return $temp;
    }
}
