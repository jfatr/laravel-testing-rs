<?php
declare(strict_types=1);

use PhpParser\Node\{Expr as E, Scalar as S, Stmt as T, Name, Identifier};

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

    // Only factories with a fixed result class. In particular, collect()->first(),
    // optional($x, $callback) and container bindings can return application objects.
    private function factoryOwner(E $receiver): ?string
    {
        if ($receiver->getAttribute('projectProperty')) return null;
        if ($receiver instanceof E\Variable && is_string($receiver->name)) {
            $local=$this->variables[$receiver->name] ?? null;
            return $this->fixtureReceivers['factory:$'.$receiver->name.':'.$local] ?? null;
        }
        if ($receiver instanceof E\FuncCall && $receiver->name instanceof Name && !$receiver->isFirstClassCallable() &&
            !isset($this->helpers[(string)$receiver->name])) {
            if (called($receiver,['collect'])) return Illuminate\Support\Collection::class;
            if (count($receiver->args)===1 && !$receiver->args[0]->unpack && !$receiver->args[0]->name) {
                if (called($receiver,['str'])) return Illuminate\Support\Stringable::class;
                if (called($receiver,['optional'])) return Illuminate\Support\Optional::class;
            }
        }
        if (!$receiver instanceof E\StaticCall || !$receiver->class instanceof Name ||
            !$receiver->name instanceof Identifier || $receiver->isFirstClassCallable()) return null;
        $class=ltrim($this->name($receiver->class),'\\');
        $method=strtolower((string)$receiver->name);
        if ($class===Illuminate\Support\Str::class && $method==='of') return Illuminate\Support\Stringable::class;
        $methods=match ($class) {
            Illuminate\Support\Collection::class, Illuminate\Support\LazyCollection::class =>
                ['make','wrap','range','times','empty','fromjson'],
            DateTime::class => ['createfrominterface','createfromimmutable','createfromtimestamp'],
            DateTimeImmutable::class => ['createfrominterface','createfrommutable','createfromtimestamp'],
            Closure::class => ['fromcallable'],
            default => [],
        };
        return in_array($method,$methods,true) ? $class : null;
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
        $written=[];
        foreach ($call->args as $i=>$argument) {
            must(!$argument instanceof PhpParser\Node\Arg || !$argument->name,$argument,'positional output call');
            $last=array_key_last($outputs);
            if (isset($outputs[$i]) || ($i>$last && $outputs[$last]->variadic)) $written[$i]=true;
        }
        return $this->outputArguments($call,$written,[$this->value($call->name)],'asClosure($args[0])');
    }

    /**
     * Give PHP the lvalue itself. Its call opcode knows the actual signature, including
     * overrides, magic dispatch and named arguments. A detached copy loses writes from
     * callbacks and bypasses typed properties and indirect modification diagnostics.
     */
    private function outputArguments(E\CallLike $call,array $outputs,array $values,string $target,bool $known=true): string
    {
        $slots=[];
        foreach ($call->args as $i=>$argument) {
            must($argument instanceof PhpParser\Node\Arg && !$argument->byRef && !$argument->unpack,$argument,'positional output call');
            $arg=$argument->value;
            $prefix=$argument->name ? $argument->name.': ' : '';
            if (!isset($outputs[$i])) {
                $slots[]=$prefix.'$args['.count($values).']';
                $values[]=$this->value($arg);
                continue;
            }
            // A literal or a computed value must still be a non-lvalue at the PHP call.
            if (!$known && !$arg instanceof E\Variable && !$arg instanceof E\PropertyFetch &&
                !$arg instanceof E\ArrayDimFetch && !$arg instanceof E\StaticPropertyFetch) {
                $slots[]=$prefix.'($args['.count($values).'] ?? null)';
                $values[]=$this->value($arg);
                continue;
            }
            // Binding a slot can create a key or property, or make a later
            // array copy share the reference. Never bind it in a separate step.
            if (!$known || !$arg instanceof E\Variable)
                must(!$this->needsEarlyArgument($call,$i,$arg),$arg,'ambiguous output order');
            if ($arg instanceof E\PropertyFetch && $arg->name instanceof Identifier) {
                $slot='$args['.count($values).']->'.$arg->name;
                $values[]=$this->value($arg->var);
            } else {
                $keys=[];
                while ($arg instanceof E\ArrayDimFetch && $arg->dim) {
                    array_unshift($keys,$arg->dim);
                    $arg=$arg->var;
                }
                must($arg instanceof E\Variable && is_string($name=$arg->name) && $name!=='this',$arg,'local output argument');
                must(isset($this->variables[$name]) || $known,$arg,'uninitialized argument of unknown signature');
                $cell=$this->variables[$name] ?? $this->references[$name] ?? '';
                if (!str_starts_with($cell,'_promoted_')) {
                    must(!isset($this->references[$name]),$arg,'shared output without a PHP cell');
                    $cell='_promoted_'.count($this->lines);
                    $initial=isset($this->variables[$name]) ? $this->localValue($name) : 'Null';
                    $this->lines[]="let $cell = ".$this->invoke('(object)["value"=>$args[0]]',[$initial]).';';
                }
                $this->variables[$name]=$cell;
                $slot='$args['.count($values).']->value';
                $values[]=$cell.'.clone()';
                foreach ($keys as $key) {
                    $slot.='[$args['.count($values).']]';
                    $values[]=$this->value($key);
                }
            }
            $slots[]=$prefix.$slot;
        }
        $code=$this->checksArguments($target,$call,$outputs).'('.implode(',',$slots).')';
        return $this->invoke($code,$values);
    }

    private function needsEarlyArgument(E\CallLike $call,int $i,E $slot): bool
    {
        if ($i+1===count($call->args)) return false;
        $base=$slot;
        while ($base instanceof E\PropertyFetch || $base instanceof E\ArrayDimFetch) $base=$base->var;
        $root=$base instanceof E\Variable && is_string($base->name) ? $base->name : null;
        foreach (array_slice($call->args,$i+1) as $later) {
            $value=$later->value;
            if (($value instanceof E\Variable && is_string($value->name)) || $this->literalValue($value)) continue;
            if (!$value instanceof E\Closure && !$value instanceof E\ArrowFunction) return true;
            if ($slot instanceof E\Variable || $root==='this') continue;
            // Captures happen at creation, including implicit uses inside
            // nested arrows. An explicit reference keeps the live cell.
            if ($value instanceof E\Closure) {
                foreach ($value->uses as $use)
                    if (!$use->byRef && ($root===null || $use->var->name===$root)) return true;
            } elseif ((new PhpParser\NodeFinder)->findFirst($value->expr,static fn($node)=>
                $node instanceof E\Variable && ($root===null || !is_string($node->name) || $node->name===$root))) return true;
        }
        return false;
    }

    /**
     * The arguments of a call that these signatures, or any method of the application with its name, take by reference.
     *
     * @return array<int,true>
     */
    private function outputPositions(E\MethodCall|E\StaticCall|E\NullsafeMethodCall|E\New_ $call,?array $signatures=null): array
    {
        if ($call instanceof E\New_) $method='__construct';
        elseif ($call->name instanceof Identifier && !$call->isFirstClassCallable()) $method=strtolower((string)$call->name);
        else return [];
        if (!$call->args) return [];
        $signatures ??= $this->referenceMethods()[$method] ?? [];
        // A state can retain a reference until create() evaluates its callback.
        // Look up factory signatures only on factory chains, not e.g. HTTP withToken().
        if ($call instanceof E\MethodCall && $this->applicationRoot!==null) {
            $receiver=$call->var;
            while ($receiver instanceof E\MethodCall) $receiver=$receiver->var;
            if ($receiver instanceof E\StaticCall && $receiver->name instanceof Identifier &&
                strtolower((string)$receiver->name)==='factory')
                $signatures=array_merge($signatures,$this->referenceMethods('database/factories')[$method] ?? []);
        }
        if (!$signatures) return [];
        $outputs=[];
        foreach ($call->args as $i=>$argument) {
            // Nothing after a spread has a known place.
            if (!$argument instanceof PhpParser\Node\Arg) return [];
            must(!$argument->unpack,$argument,'spread into possible reference parameters');
            foreach ($signatures as $signature) {
                $at=$argument->name ? array_search((string)$argument->name,$signature['names'],true) : $i;
                $last=array_key_last($signature['positions']);
                if ($at===false) {
                    if ($signature['positions'][$last]) $outputs[$i]=true;
                    continue;
                }
                if (isset($signature['positions'][$at]) || ($at>$last && $signature['positions'][$last])) $outputs[$i]=true;
            }
        }
        return $outputs;
    }

    /** @var array<string,array<string,list<array>>> by application and method */
    private array $referenceMethods=[];

    /** @return array<string,list<array{names:list<string>,positions:array<int,bool>}>> those of the application with a parameter by reference */
    private function referenceMethods(string $directory='app'): array
    {
        $found=&$this->referenceMethods[$folder=$this->applicationRoot.'/'.$directory];
        if ($found!==null) return $found;
        $found=[];
        if ($directory==='app') foreach ($this->serviceOutputs as $methods) foreach ($methods as $method=>$signature) $found[$method][]=$signature;
        foreach ($this->applicationRoot===null ? [] : self::methodsByReference($folder) as $method=>$list) $found[$method]=[...$found[$method] ?? [],...$list];
        return $found;
    }

    // One time for every file of the project.
    private static function methodsByReference(string $folder): array
    {
        static $read=[];
        if (isset($read[$folder])) return $read[$folder];
        $found=[];
        if (!is_dir($folder)) return $read[$folder]=[];
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($folder,FilesystemIterator::SKIP_DOTS)) as $file) {
            if ($file->getExtension()!=='php' || !preg_match('~&\s*(?:\.\.\.\s*)?\$~',$code=file_get_contents($file->getPathname()))) continue;
            preg_match_all('~\bfunction\s+&?\s*(\w+)\s*(\((?:[^()\'"]|\'[^\']*\'|"[^"]*"|(?2))*+\))~',$code,$methods,PREG_SET_ORDER);
            foreach ($methods as [,$method,$list]) {
                // Each variable of the list is a parameter: defaults are constant.
                preg_match_all('~(&\s*)?(\.\.\.\s*)?\$(\w+)~',$list,$parameters,PREG_SET_ORDER);
                $positions=[];
                foreach ($parameters as $i=>$parameter) if ($parameter[1]!=='') $positions[$i]=$parameter[2]!=='';
                if ($positions) $found[strtolower($method)][]=['names'=>array_column($parameters,3),'positions'=>$positions];
            }
        }
        return $read[$folder]=$found;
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
            // What an expression writes only on some paths is written in a block of Rust, and read after it.
            $conditional = match (true) {
                $node instanceof E\BinaryOp\BooleanAnd, $node instanceof E\BinaryOp\BooleanOr, $node instanceof E\BinaryOp\Coalesce=>$node->right,
                $node instanceof E\AssignOp\Coalesce=>$node->expr,
                $node instanceof E\Match_=>array_map(static fn($arm)=>[array_slice($arm->conds ?? [],0),$arm->body],$node->arms),
                $node instanceof E\MethodCall, $node instanceof E\NullsafeMethodCall=>$this->afterNullsafe($node) ? $node->args : [],
                $node instanceof E\ArrayDimFetch=>$this->afterNullsafe($node) ? $node->dim : [],
                default=>null,
            };
            if ($conditional) yield from $this->writes($conditional);
            if (($node instanceof E\MethodCall || $node instanceof E\NullsafeMethodCall) && $this->afterNullsafe($node)) yield from $this->writes($node,true);
            // branch() and statement() publish the plain forms: if ($x = f()) and if (($x = f()) !== null).
            if ($node instanceof T\If_) {
                $first = $node->cond instanceof E\BinaryOp\Identical || $node->cond instanceof E\BinaryOp\NotIdentical ? $node->cond->left : $node->cond;
                if (!$first instanceof E\Assign || !$first->var instanceof E\Variable) yield from $this->writes($node->cond);
                foreach ($node->elseifs as $other) yield from $this->writes($other->cond);
            }
            if (($node instanceof T\If_ || $node instanceof T\While_ || $node instanceof T\Do_ || $node instanceof T\For_ ||
                $node instanceof T\Foreach_ || $node instanceof T\TryCatch || $node instanceof T\Switch_ || $node instanceof E\Ternary) &&
                ($this->outputClosures || $this->referenceMethods())) yield from $this->writes($node,true);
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

    // The functions of PHP that change their first argument.
    private const array WRITES_FIRST=['array_pop','array_shift','array_push','array_unshift','array_splice','array_walk','sort','rsort','usort','uasort','uksort',
        'ksort','krsort','asort','arsort','natsort','natcasesort','shuffle','settype','data_set','data_forget'];

    /** The variables that these expressions write in this function; with $calls, only those that calls of the application do. */
    private function writes($node,bool $calls=false): iterable
    {
        if (is_array($node)) {
            foreach ($node as $child) yield from $this->writes($child,$calls);
            return;
        }
        if (!$node instanceof PhpParser\Node || $node instanceof PhpParser\Node\FunctionLike || $node instanceof T\Class_) return;
        $targets=[];
        if (!$calls && ($node instanceof E\Assign || $node instanceof E\AssignOp || $node instanceof E\PreInc || $node instanceof E\PostInc ||
            $node instanceof E\PreDec || $node instanceof E\PostDec)) $targets[]=$node->var;
        if ($node instanceof E\MethodCall || $node instanceof E\StaticCall || $node instanceof E\NullsafeMethodCall ||
            ($node instanceof E\New_ && $node->args && isset($this->referenceMethods()['__construct'])))
            foreach ($this->outputPositions($node) as $i=>$_) $targets[]=$node->args[$i]->value;
        if ($node instanceof E\FuncCall && $node->name instanceof E\Variable && is_string($node->name->name))
            foreach ($this->outputClosures[$node->name->name] ?? [] as $i=>$_) $targets[]=$node->args[$i]->value ?? null;
        if (!$calls && called($node,self::WRITES_FIRST) && ($node->args[0] ?? null) instanceof PhpParser\Node\Arg) $targets[]=$node->args[0]->value;
        while ($targets) {
            $target=array_pop($targets);
            while ($target instanceof E\ArrayDimFetch) $target=$target->var;
            if ($target instanceof E\List_) foreach ($target->items as $item) $targets[]=$item?->value;
            elseif ($target instanceof E\Variable && is_string($target->name) && $target->name!=='this') yield $target->name;
        }
        foreach ($node->getSubNodeNames() as $key) yield from $this->writes($node->$key,$calls);
    }

    /**
     * Translates a part that only some paths run. What it assigns for the first time may have no value after it,
     * where PHP raises an error, so the rest does not have that variable.
     */
    private function onSomePaths($node, Closure $translate): string
    {
        $before = $this->variables;
        $result = $translate();
        foreach ($this->writes($node) as $name) if (!isset($before[$name]) && isset($this->references[$name])) unset($this->variables[$name]);
        return $result;
    }

    // Where the condition is true, what it assigned on the way has its value.
    private function assumeTrue($condition): void
    {
        foreach ($this->assignedWhenTrue($condition) as $name)
            if (!isset($this->variables[$name]) && isset($this->references[$name])) $this->variables[$name] = $this->references[$name];
    }

    // while (($line = next()) !== null): the names, when nothing reads them before.
    private function assignedAlways($condition): array
    {
        if ($condition instanceof E\BinaryOp\BooleanAnd || $condition instanceof E\BinaryOp\BooleanOr) return $this->assignedAlways($condition->left);
        $first = $condition instanceof E\BinaryOp || $condition instanceof E\BooleanNot ? $condition->left ?? $condition->expr : $condition;
        if (!$first instanceof E\Assign || !$first->var instanceof E\Variable || !is_string($name=$first->var->name)) return [];
        return (new PhpParser\NodeFinder)->findFirst([$first->expr],static fn($node)=>$node instanceof E\Variable && $node->name===$name) ? [] : [$name];
    }

    private function assignedWhenTrue($node): iterable
    {
        if (is_array($node)) {
            foreach ($node as $child) yield from $this->assignedWhenTrue($child);
            return;
        }
        if (!$node instanceof PhpParser\Node || $node instanceof PhpParser\Node\FunctionLike || $node instanceof T\Class_ || $node instanceof E\NullsafeMethodCall ||
            (($node instanceof E\MethodCall || $node instanceof E\ArrayDimFetch) && $this->afterNullsafe($node))) return;
        if ($node instanceof E\Assign && $node->var instanceof E\Variable && is_string($node->var->name)) yield $node->var->name;
        // The other side did not run, or not for sure.
        $sure = match (true) {
            $node instanceof E\BinaryOp\BooleanOr, $node instanceof E\BinaryOp\Coalesce=>['left'],
            $node instanceof E\Ternary, $node instanceof E\Match_=>['cond'],
            $node instanceof E\AssignOp\Coalesce=>[],
            // !($a && $b = 1) is true without the assignment.
            $node instanceof E\BinaryOp\BooleanAnd=>['left','right'],
            default=>$node->getSubNodeNames(),
        };
        foreach ($sure as $key) {
            $child = $node->$key;
            // Only the condition itself is true: an operand of another operator can be false.
            if ($child instanceof E\BinaryOp\BooleanAnd && !$node instanceof E\BinaryOp\BooleanAnd) $child = $child->left;
            yield from $this->assignedWhenTrue($child);
        }
    }

    // Whether a null before ?-> in the chain leaves the call out, with its arguments.
    private function afterNullsafe(E $call): bool
    {
        for ($node=$call;$node instanceof E\MethodCall || $node instanceof E\PropertyFetch || $node instanceof E\ArrayDimFetch;$node=$node->var);
        return $node instanceof E\NullsafeMethodCall || $node instanceof E\NullsafePropertyFetch;
    }

    private function writesTo(E\Variable $variable,$node): bool
    {
        return is_string($variable->name) && in_array($variable->name,[...$this->writes($node)],true);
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

    /** @var array<string,array<int,PhpParser\Node\Param>> the parameters by reference of the closures that the variables of this function have */
    private array $outputClosures = [];

    private function sharedCaptures(array $body): array
    {
        $names = [];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf($body,E\Closure::class) as $closure)
            foreach ($closure->uses as $use) if ($use->byRef) $names[$use->var->name] = true;
        return $names;
    }

    private function prepareReferences(array $body, array $inherited = []): void
    {
        $this->outputClosures = [];
        $this->indexLocalWrites($body);
        $this->references = $inherited;
        $outputs=null;
        foreach ($this->referenceNames($body) as $name) {
            if (isset($this->references[$name])) continue;
            $slot = '_shared_'.count($this->lines);
            $initial = 'Null';
            if (isset($this->variables[$name])) {
                $initial = $this->variables[$name].'.clone()';
                $this->variables[$name] = $slot;
            }
            // A callback and the method it runs inside must use the very same PHP property.
            // One that a closure of the application changes is also that of PHP.
            $kept ??= $this->drivesPage() ? $this->sharedCaptures($body) : [];
            $outputs ??= $kept+(($this->outputClosures || $this->referenceMethods()) ? array_fill_keys([...$this->writes($body,true)],true) : []);
            if (isset($outputs[$name])) {
                $slot = '_promoted_'.count($this->lines);
                $this->lines[] = "let $slot = ".$this->invoke('(object)["value"=>$args[0]]',[$initial]).';';
                if (isset($this->variables[$name])) $this->variables[$name]=$slot;
                $this->references[$name]=$slot;
                continue;
            }
            // Allocation alone must not make an uninitialized local available.
            $this->lines[] = "let $slot = Shared::new($initial);";
            $this->references[$name] = $slot;
        }
    }

    private function assignLocal(string $name, string $value): void
    {
        if (!isset($this->variables[$name]) && str_starts_with($this->references[$name] ?? '','_promoted_'))
            $this->variables[$name]=$this->references[$name];
        if (str_starts_with($this->variables[$name] ?? '','_promoted_')) {
            $this->invoke('$args[0]->value = $args[1]',[$this->variables[$name].'.clone()',$value]);
            return;
        }
        if (isset($this->references[$name])) {
            $slot = $this->references[$name];
            $this->lines[] = "$slot.replace($value);";
            $value = $slot;
        }
        // Separate blocks can reuse the same line number and thus the same _local_N.
        unset($this->fixtureReceivers['factory:$'.$name.':'.$value]);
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
