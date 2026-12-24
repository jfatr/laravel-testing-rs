<?php
// What observers, `creating` closures and `afterMaking` do to a row before it is written, as Rust for the hooks of its model.
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Stmt as T;
use PhpParser\NodeFinder;
use PhpParser\NodeTraverser;
use PhpParser\NodeVisitorAbstract;
use PhpParser\NodeVisitor\CloningVisitor;

trait Deeds
{
    private array $label = [];     // the blocks that `return` and `continue` leave
    private int $labels = 0;
    private bool $alone = false;   // whether it asks who is logged in, which a hook does not know

    // [the Rust for a new row, the Rust for one that changes] of an observer's method.
    private function observed(array $m, string $listener, string $event): array
    {
        [$class, $name] = [...explode('@', $listener),$event];
        if (!class_exists($class) || !str_starts_with((string)(new ReflectionClass($class))->getFileName(), $this->root.'/app/')) throw new NoRust("an observer of a package: $class");
        $method = $this->parse((new ReflectionClass($class))->getFileName())[$name] ?? throw new NoRust("an observer: $listener");
        $this->self = $class;
        return $this->bodies($m, $method->stmts, $method->params[0]->var->name ?? throw new NoRust('it receives no model'), $event);
    }

    private function bodies(array $m, array $statements, string $row, string $event): array
    {
        $this->alone = $this->unlocked = false;
        return [$event==='updating' ? '' : $this->deeds($statements, [$row=>['row:'.$m['class'],'draft']]),$event==='creating' ? '' : $this->deeds($statements, [$row=>['model:'.$m['class'],'self']])];
    }

    // configure(): what each afterMaking() does to the row. What it does after creating it stays out.
    private function configured(array &$m, T\ClassMethod $method): void
    {
        $calls = [];
        for ($x=($method->stmts[0] ?? null)?->expr ?? null;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        if (count($method->stmts ?? [])!==1 || !$calls) { $this->skip($m['class'], 'state', 'configure', 'it does more than a chain of callbacks'); return; }
        $making = [];
        foreach ($calls as $call) {
            $does = $call->args[0]->value ?? null;
            // if ($contact->contactDatums()->doesntExist()) $contact->contactDatums()->save(ContactDatum::factory()->make());
            if ((string)$call->name==='afterCreating' && $does instanceof E\Closure && count($does->stmts)===1 && ($only=$does->stmts[0]) instanceof T\If_ && !$only->else && $only->cond instanceof E\MethodCall && (string)$only->cond->name==='doesntExist' && count($only->stmts)===1
                && ($save=$only->stmts[0]->expr ?? null) instanceof E\MethodCall && (string)$save->name==='save' && $save->var instanceof E\MethodCall && $only->cond->var instanceof E\MethodCall && (string)$save->var->name===(string)$only->cond->var->name
                && ($child=$save->args[0]->value) instanceof E\MethodCall && (string)$child->name==='make' && !$child->args && $child->var instanceof E\StaticCall && (string)$child->var->name==='factory') {
                foreach ($m['relations'] as $relation) if ($relation['name']===(string)$save->var->name && $relation['model']===(string)$child->var->class && str_starts_with($relation['type'] ?? '', 'HasMany<')) { $m['after'][] = [self::ident($relation['field']),$relation['model']]; continue 2; }
            }
            if ((string)$call->name!=='afterMaking') { $this->skip($m['class'], 'state', 'configure', 'PHP runs it on every row of this factory: after creating it'); continue; }
            try {
                if (!$does instanceof E\Closure) throw new NoRust('it receives no closure');
                if (!$this->marks($m)) throw new NoRust('its table has no created_at that marks a row of the factory');
                $this->alone = false;
                $rust = $this->deeds($does->stmts, [$does->params[0]->var->name=>['row:'.$m['class'],'draft']]);
                $making[] = [$rust,$this->wanted];
            } catch (NoRust $e) {
                $this->skip($m['class'], 'state', 'configure', 'it completes each row before saving it: '.$e->getMessage());
            }
        }
        if ($making) $m['making'] = $making;
    }

    // [what the definition gives, the test of the hook, what takes the marks away]. A test may override one date, hardly the three.
    private function marks(array $m): ?array
    {
        $give = $clear = ''; $tests = [];
        foreach (array_filter([$m['model']->usesTimestamps() ? $m['model']->getCreatedAtColumn() : null,$m['model']->usesTimestamps() ? $m['model']->getUpdatedAtColumn() : null,$m['soft']]) as $column) {
            $field = $m['fields'][$column] ?? null;
            $own = self::ident($field['field'] ?? $column);
            if (($field['type'] ?? null)!=='Timestamp' || str_contains($m['factory']['definition'][0] ?? '', "\n            $own: ")) continue;
            $mark = $field['nullable'] ? 'Some(crate::dates::MARK)' : 'crate::dates::MARK';
            $now = $field['zone'] ? 'laravel::now().timestamp()' : 'crate::dates::now_as_stored()';
            $gone = $column===$m['soft'] ? 'None' : ($field['nullable'] ? "Some($now)" : $now);
            $give .= "            $own: crate::dates::MARK,\n";
            $tests[] = "draft.get({$m['name']}::$own) == Some(&$mark)";
            $clear .= 'if '.end($tests)." { draft.set({$m['name']}::$own, $gone); } ";
        }
        return $tests ? [$give,implode(' || ', $tests),$clear] : null;
    }

    // The body of a function that returns nothing.
    private function deeds(array $statements, array $scope): string
    {
        $kept = [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->label];
        [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs] = [true, false, null, null, []];
        try {
            $rust = $this->labelled(fn()=>$this->acts($this->inPlace($statements), $scope));
            if (preg_match('/\bfake\b(?!::)/', $rust)) throw new NoRust('a random value');
            $this->wanted = $this->needs;
            return $rust;
        } finally {
            [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->label] = $kept;
        }
    }

    // What a hook does otherwise than Eloquent goes to the report.
    private function differs(string $class, string $event, string $what): void
    {
        if ($this->alone) $this->skip($class, 'difference', $event, "$what asks who is logged in, and here nobody is: give that column");
        if ($this->unlocked) $this->skip($class, 'difference', $event, "$what locks the rows that it reads, and laravel-rust does not");
    }

    private bool $unlocked = false;
    private array $wanted = [];    // the factories that the last deeds() uses

    private function labelled(Closure $write): string
    {
        $label = "'done".(++$this->labels);
        $this->label[] = $label;
        try { $rust = $write(); } finally { array_pop($this->label); }
        // Leaving at its very end is no leaving.
        $rust = preg_replace('/break '.$label.'; $/', '', $rust);
        return str_contains($rust, "break $label;") ? "$label: { $rust} " : $rust;
    }

    // A query kept in a variable goes where the variable is used, and `clone` of it too.
    private function inPlace(array $statements): array
    {
        $query = static function (E $x): bool {
            for ($last=$x;$x instanceof E\MethodCall;$x=$x->var);
            return $last instanceof E\MethodCall && $x instanceof E\StaticCall && in_array((string)$last->name, ['where','whereNull','whereNotNull','withoutGlobalScopes','whereIn','whereKey'], true);
        };
        $finder = new NodeFinder; $found = [];
        foreach ($finder->findInstanceOf($statements, E\Assign::class) as $set) if ($set->var instanceof E\Variable && is_string($set->var->name)) $found[$set->var->name][] = $set->expr;
        $found = array_map(static fn($one)=>$one[0], array_filter($found, static fn($one)=>count($one)===1 && $query($one[0])));
        if (!$found) return $statements;
        $tree = (new NodeTraverser(new CloningVisitor, new class($found) extends NodeVisitorAbstract {
            public function __construct(private array $found) {}
            public function enterNode(Node $node) { return $node instanceof T\Expression && $node->expr instanceof E\Assign && $node->expr->var instanceof E\Variable && isset($this->found[$node->expr->var->name]) ? new T\Nop : null; }
            public function leaveNode(Node $node)
            {
                if ($node instanceof E\Variable && is_string($node->name) && isset($this->found[$node->name])) return $this->found[$node->name];
                return $node instanceof E\Clone_ && $node->expr instanceof E\MethodCall ? $node->expr : null;
            }
        }))->traverse($statements);
        return $tree;
    }

    // A variable whose value is known and names a class: $class::query() and `instanceof $class`.
    private function named(array $statements, array $scope): array
    {
        $names = array_filter($scope, static fn($one)=>$one[0]==='const' && is_string($one[1]) && class_exists($one[1]));
        return !$names ? $statements : (new NodeTraverser(new CloningVisitor, new class($names) extends NodeVisitorAbstract {
            public function __construct(private array $names) {}
            public function leaveNode(Node $node)
            {
                if (($node instanceof E\StaticCall || $node instanceof E\Instanceof_) && $node->class instanceof E\Variable && isset($this->names[$node->class->name])) $node->class = new Node\Name\FullyQualified($this->names[$node->class->name][1]);
                return null;
            }
        }))->traverse($statements);
    }

    private function acts(array $statements, array &$scope): string
    {
        $rust = ''; $changed = [];
        $sets = array_filter((new NodeFinder)->findInstanceOf($statements, E\Assign::class), static fn($set)=>$set->var instanceof E\Variable);
        foreach (array_count_values(array_map(static fn($set)=>(string)$set->var->name, $sets)) as $name=>$times) if ($times>1 || isset($scope[$name])) $changed[$name] = true;
        foreach ($this->named($statements, $scope) as $statement) {
            if ($statement instanceof T\Nop) continue;
            if ($statement instanceof T\Return_ && $statement->expr) { $rust .= $this->act($statement->expr, $scope, $changed); $statement = new T\Return_; }
            if ($statement instanceof T\Return_) return $rust.'break '.$this->label[array_key_last(array_filter($this->label, static fn($one)=>str_starts_with($one, "'done")))].'; ';
            if ($statement instanceof T\Continue_) return $rust.'break '.end($this->label).'; ';
            if ($statement instanceof T\If_) {
                $else = $statement->else->stmts ?? [];
                foreach (array_reverse($statement->elseifs) as $more) $else = [new T\If_($more->cond, ['stmts'=>$more->stmts,'else'=>$else ? new T\Else_($else) : null])];
                $known = $this->folded($statement->cond, $scope);
                if ($known!==null) { $rust .= $this->acts($known ? $statement->stmts : $else, $scope); if (preg_match('/(break \'\w+|return Err\(.*\)); $/', $rust)) return $rust; continue; }
                $narrow = $this->narrowed($statement->cond, $scope);
                $on = $statement->cond instanceof E\BinaryOp ? $statement->cond->left : null;
                $inner = $scope;
                $then = $this->acts($statement->stmts, $inner);
                // if ($x === null) return; leaves an $x that is there.
                if ($narrow && !$narrow[2] && !$else && $on instanceof E\Variable && preg_match('/(break \'\w+|return Err\(.*\)); $/s', $then)) {
                    $local = self::ident(Str::snake($on->name));
                    $rust .= "let Some($local) = {$scope[$on->name][1]} else { $then}; ";
                    $kind = $narrow[1][$on->name][0];
                    $scope[$on->name] = [$kind, in_array($kind, ['int','bool','uuid','float'], true) ? $local : "$local.clone()"];
                    continue;
                }
                $condition = $this->condition_($statement->cond, $scope);
                $inner = $scope;
                $rust .= "if $condition { $then}".($else ? ' else { '.$this->acts($else, $inner).'}' : '').' ';
                continue;
            }
            if ($statement instanceof T\Foreach_) {
                $list = $this->quietly($statement->expr)[0] ?? throw new NoRust('a loop over a list that is not constant');
                if (!is_array($list) || count($list)>12) throw new NoRust('a loop over a list that is not constant');
                foreach ($list as $key=>$value) {
                    $inner = $scope;
                    if ($statement->keyVar) $inner[$statement->keyVar->name] = ['const',$key];
                    $inner[$statement->valueVar->name] = ['const',$value];
                    $rust .= $this->turn(fn()=>$this->acts($statement->stmts, $inner));
                }
                continue;
            }
            if (!$statement instanceof T\Expression) throw new NoRust('a '.basename(str_replace('\\', '/', $statement::class)));
            $rust .= $this->act($statement->expr, $scope, $changed);
            if ($statement->expr instanceof E\Throw_) return $rust;
        }
        return $rust;
    }

    // One turn of a loop, which `continue` leaves.
    private function turn(Closure $write): string
    {
        $this->label[] = $label = "'turn".(++$this->labels);
        try { $rust = $write(); } finally { array_pop($this->label); }
        $rust = preg_replace('/break '.$label.'; $/', '', $rust);
        return str_contains($rust, "break $label;") ? "$label: { $rust} " : $rust;
    }

    // [class, its Rust name, how it is held] of a variable that holds the row being written.
    private function held(E $x, array $scope): ?array
    {
        [$type, $rust] = $x instanceof E\Variable && is_string($x->name) ? $scope[$x->name] ?? [null,null] : [null,null];
        if (!is_string($type)) return null;
        if (str_starts_with($type, 'row:')) return [substr($type, 4),'draft'];
        return str_starts_with($type, 'model:') && $rust==='self' ? [substr($type, 6),'self'] : null;
    }

    private function act(E $x, array &$scope, array $changed): string
    {
        if ($x instanceof E\Throw_) return 'return Err('.$this->refusal($x->expr, $scope).'); ';
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array($test=class_basename((string)$x->name), ['abort_if','abort_unless'], true)) {
            $condition = $this->condition_($x->args[0]->value, $scope);
            $status = $this->constant($x->args[1]->value);
            return 'if '.($test==='abort_if' ? $condition : "!($condition)").' { return Err('.(isset($x->args[2]) ? "laravel::abort_with($status, ".quote((string)$this->constant($x->args[2]->value)).')' : "laravel::abort($status)").'); } ';
        }
        // $row->column = ..., $row->column ??= ..., $row->setAttribute('column', ...) and $row->fill([...]).
        $sets = [];
        if (($x instanceof E\Assign || $x instanceof E\AssignOp\Coalesce) && $x->var instanceof E\PropertyFetch && ($on=$this->held($x->var->var, $scope))) $sets[] = [(string)$x->var->name,$x->expr,$x instanceof E\AssignOp\Coalesce];
        elseif ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($on=$this->held($x->var, $scope))) {
            if ((string)$x->name==='setAttribute') $sets[] = [$this->constant($x->args[0]->value),$x->args[1]->value,false];
            elseif (in_array((string)$x->name, ['fill','forceFill'], true) && $x->args[0]->value instanceof E\Array_) foreach ($x->args[0]->value->items as $item) $sets[] = [$this->constant($item->key),$item->value,false];
            else throw new NoRust("it calls {$x->name}()");
        }
        if ($sets) {
            [$class, $held] = $on; $m = $this->models[$class]; $rust = '';
            foreach ($sets as [$name,$value,$missing]) {
                $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
                // $row->settings = $row->settings: the cast fills in what is missing.
                if ($value instanceof E\PropertyFetch && (string)$value->name===$name && $this->held($value->var, $scope)) {
                    $new = $m['model']->newInstance(); $new->$name = $new->$name;
                    $json = $new->getAttributes()[$name] ?? null;
                    if (!is_string($json) || $field['type']!=='Json<Value>') throw new NoRust("it sets $name to itself");
                    $rust .= self::write_($m, $field, $held, $this->exact($field, 'json', 'json!('.self::json(json_decode($json)).')'), true);
                    continue;
                }
                $given = $this->cast($m, $name, $value, $scope) ?? $this->typed($value, $scope);
                $written = $this->exact($field, ...$given);
                $rust .= self::write_($m, $field, $held, $written, $missing);
            }
            return $rust;
        }
        // Another method of the application, on the same row.
        if ($found = $this->called($x, $scope)) {
            [$class, $method, $args] = $found;
            if ($this->depth>5) throw new NoRust("it calls {$method->name}()");
            $inner = []; $rust = '';
            foreach ($method->params as $at=>$param) {
                $name = $param->var->name; $value = $args[$at] ?? $param->default ?? throw new NoRust("{$method->name}() without an argument");
                if ($this->held($value, $scope)) { $inner[$name] = $scope[$value->name]; continue; }
                [$type, $given] = $this->typed($value, $scope);
                if ($type==='const' || !str_contains((string)(is_string($given) ? $given : ''), '(')) { $inner[$name] = [$type,$given]; continue; }
                $local = self::ident(Str::snake($name)).'_'.(++$this->labels);
                $rust .= "let $local = $given; ";
                $inner[$name] = [$type, in_array($type, ['int','bool','uuid','float'], true) ? $local : "$local.clone()"];
            }
            $outer = $this->self; $labels = $this->label; $this->self = $class; $this->label = []; ++$this->depth;
            try {
                $body = $this->labelled(fn()=>$this->acts($this->inPlace($method->stmts ?? []), $inner));
            } finally { [$this->self, $this->label] = [$outer, $labels]; --$this->depth; }
            return $rust==='' ? $body : "{ $rust$body} ";
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && ($x->expr instanceof E\BinaryOp\BooleanAnd || $x->expr instanceof E\BinaryOp\BooleanOr || $x->expr instanceof E\BinaryOp\Identical || $x->expr instanceof E\BinaryOp\NotIdentical || $x->expr instanceof E\BooleanNot)) {
            $local = self::ident(Str::snake($x->var->name)); $condition = $this->condition_($x->expr, $scope);
            if (isset($changed[$x->var->name])) throw new NoRust('a condition that changes');
            $scope[$x->var->name] = ['bool',$local];
            return "let $local = $condition; ";
        }
        return $this->statement($x, $scope, $changed, 'the observer');
    }

    private static function write_(array $m, array $field, string $held, string $written, bool $missing): string
    {
        $column = "{$m['name']}::".self::ident($field['field']); $own = 'self.'.self::ident($field['field']);
        if ($held==='self') return $missing ? ($field['nullable'] ? "if $own.is_none() { $own = $written; } " : '') : "$own = $written; ";
        return $missing ? "if draft.get($column).".($field['nullable'] ? 'is_none_or(Option::is_none)' : 'is_none()')." { let value = $written; draft.set($column, value); } " : "{ let value = $written; draft.set($column, value); } ";
    }

    // [class, method, arguments] of $this->method(), $this->service->method(), app(Service::class)->method() and Service::method().
    private function called(E $x, array $scope): ?array
    {
        if (!$x instanceof E\MethodCall && !$x instanceof E\StaticCall || !$x->name instanceof Node\Identifier) return null;
        $class = $x instanceof E\StaticCall ? ($x->class instanceof Node\Name ? (in_array((string)$x->class, ['self','static'], true) ? $this->self : (string)$x->class) : null) : $this->service($x->var);
        $name = (string)$x->name;
        if (!$class || isset($this->models[$class]) || !str_starts_with($class, 'App\\') && !str_starts_with($class, 'Database\\') || !method_exists($class, $name)) return null;
        $method = new ReflectionMethod($class, $name);
        if (!str_starts_with((string)$method->getFileName(), $this->root.'/') || str_contains((string)$method->getFileName(), '/vendor/')) return null;
        $node = $this->parse($method->getFileName())[$name] ?? null;
        $args = [];
        foreach ($x->args as $at=>$arg) {
            if (!$arg instanceof Node\Arg || $arg->unpack) throw new NoRust('an unpacked argument');
            if ($arg->name) { foreach ($node->params as $place=>$param) if ($param->var->name===(string)$arg->name) $args[$place] = $arg->value; } else $args[$at] = $arg->value;
        }
        return $node ? [$method->getDeclaringClass()->name,$node,$args] : null;
    }

    // The class of $this, of a service that the constructor receives and of app(Service::class).
    private function service(E $x): ?string
    {
        if ($x instanceof E\Variable && $x->name==='this') return $this->self;
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='app' && count($x->args)===1) return is_string($name=$this->quietly($x->args[0]->value)[0] ?? null) ? $name : null;
        if ($x instanceof E\PropertyFetch && $x->var instanceof E\Variable && $x->var->name==='this' && $x->name instanceof Node\Identifier && property_exists($this->self, (string)$x->name)) {
            $type = (new ReflectionProperty($this->self, (string)$x->name))->getType();
            return $type instanceof ReflectionNamedType && class_exists($type->getName()) ? $type->getName() : null;
        }
        return null;
    }

    // What an exception says.
    private function refusal(E $x, array $scope): string
    {
        $text = $x instanceof E\New_ || $x instanceof E\StaticCall ? $x->args[0]->value ?? null : null;
        if ($text instanceof E\Array_) return 'laravel::abort_with(422, '.quote((string)($this->constant($text->items[0]->value))).')';
        try { [$type, $rust] = $text ? $this->typed($text, $scope) : [null,null]; } catch (NoRust) { $type = null; }
        $class = $x instanceof E\New_ || $x instanceof E\StaticCall ? class_basename((string)$x->class) : 'an error';
        return 'laravel::Error::msg('.match (true) { $type==='const' && is_string($rust)=>quote($rust), $type==='str'=>$rust, default=>quote($class) }.')';
    }

    // What only these bodies ask of the row, or null.
    private function ofRow(E $x, array $scope): ?array
    {
        if ($x instanceof E\StaticCall && $x->class instanceof Node\Name && class_basename((string)$x->class)==='Auth' && in_array((string)$x->name, ['user','id'], true)) { $this->alone = true; return ['const',null]; }
        if ($x instanceof E\BinaryOp\Coalesce && $x->right instanceof E\Throw_) {
            [$type, $value] = $this->typed($x->left, $scope);
            $maybe = $type[0]==='?' ? substr($type, 1) : (str_starts_with($type, 'column:?') ? 'column:'.substr($type, 8) : null);
            return $maybe===null ? [$type,$value] : [$maybe,"$value.ok_or_else(|| ".$this->refusal($x->right->expr, $scope).')?'];
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='sprintf' && is_string($format=$this->quietly($x->args[0]->value)[0] ?? null)) {
            if (preg_match('/%(?![sd%])/', $format)) throw new NoRust('sprintf() with a width');
            $values = array_map(fn($arg)=>$this->typed($arg->value, $scope), array_slice($x->args, 1));
            $values = array_map(static fn($one)=>str_starts_with($one[0], 'column:?') ? ['str',$one[1].'.map(|value| value.to_string()).unwrap_or_default()'] : $one, $values);
            $values = array_map(static fn($one)=>$one[0]==='const' ? quote((string)$one[1]) : $one[1], $values);
            return ['str','format!('.implode(', ', [quote(str_replace('%%', '%', preg_replace('/%[sd]/', '{}', strtr($format, ['{'=>'{{','}'=>'}}'])))),...$values]).')'];
        }
        if ($x instanceof E\ClassConstFetch && $x->class instanceof E\Variable && (string)$x->name==='class' && ($on=$this->held($x->class, $scope))) return ['const',$on[0]];
        if ($x instanceof E\BinaryOp\Coalesce && $x->left instanceof E\ArrayDimFetch && $x->left->dim && is_array($list=$this->quietly($x->left->var)[0] ?? null)) {
            [$type, $key] = $this->typed($x->left->dim, $scope);
            if ($type==='const' && (is_string($key) || is_int($key))) return isset($list[$key]) ? ['const',$list[$key]] : $this->typed($x->right, $scope);
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='getKey' && ($on=$this->held($x->var, $scope))) return $this->ofRow(new E\PropertyFetch($x->var, $this->models[$on[0]]['key']), $scope);
        $name = $x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier ? (string)$x->name : ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='getAttribute' ? $this->constant($x->args[0]->value) : null);
        if ($name!==null && ($on=$this->held($x->var, $scope))) {
            [$class, $held] = $on; $m = $this->models[$class];
            if ($name==='exists' && !isset($m['fields']['exists'])) return ['const',$held==='self'];
            if (!isset($m['fields'][$name])) return method_exists($class, $name) ? $this->owner($class, $name, $held, false) : (isset($x->var->name) && $x instanceof E\MethodCall ? ['const',null] : null);
            $field = $m['fields'][$name];
            if ($held==='self') return ['column:'.($field['nullable'] ? '?' : '').$field['type'],'self.'.self::ident($field['field']).'.clone()'];
            return ['column:?'.$field['type'],"draft.get({$m['name']}::".self::ident($field['field']).').cloned()'.($field['nullable'] ? '.flatten()' : '')];
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($on=$this->held($x->var, $scope)) && $on[1]==='draft') {
            $m = $this->models[$on[0]];
            if ((string)$x->name==='getMorphClass') return ['const',$m['model']->getMorphClass()];
        }
        // $company->uuid of a company that may not be there.
        if ($x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && $x->var instanceof E\Variable && str_starts_with($scope[$x->var->name][0] ?? '', '?model:') && ($field=$this->models[substr($scope[$x->var->name][0], 7)]['fields'][(string)$x->name] ?? null))
            return ['column:?'.$field['type'],preg_replace('/\.clone\(\)$/', '', $scope[$x->var->name][1]).'.as_ref().'.($field['nullable'] ? 'and_then' : 'map').'(|row| row.'.self::ident($field['field']).'.clone())'];
        // $row->entityable()->withoutGlobalScopes()->first()
        if ($x instanceof E\MethodCall && (string)$x->name==='first' && !$x->args) {
            $trashed = false;
            for ($at=$x->var;$at instanceof E\MethodCall && in_array((string)$at->name, ['withoutGlobalScopes','withTrashed'], true);$at=$at->var) $trashed = true;
            if ($at instanceof E\MethodCall && !$at->args && ($on=$this->held($at->var, $scope))) return $this->owner($on[0], (string)$at->name, $on[1], $trashed);
        }
        // $row->status->isOpen() of a column that must be there.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($x->var instanceof E\PropertyFetch && $this->held($x->var->var, $scope) || $x->var instanceof E\Variable && str_starts_with($scope[$x->var->name][0] ?? '', 'column:?')) && ($found=$this->typed($x->var, $scope)) && str_starts_with($found[0], 'column:?') && in_array(substr($found[0], 8), $this->enums, true))
            return $this->typed(new E\MethodCall(new E\Variable('found'), $x->name, $x->args), ['found'=>['column:'.substr($found[0], 8),"$found[1].ok_or_else(|| laravel::Error::msg(".quote("a null for `".$x->var->name."`").'))?']]+$scope);
        // $this->service->method() that returns something.
        if (($x instanceof E\MethodCall || $x instanceof E\StaticCall) && !($x instanceof E\MethodCall && $x->var instanceof E\Variable && $x->var->name==='this') && ($found=$this->called($x, $scope))) {
            [$class, $method, $args] = $found;
            return $this->inlined($class, (string)$method->name, $args, $scope);
        }
        return null;
    }

    // The model that a polymorphic relation of the row names.
    private function owner(string $class, string $name, string $held, bool $trashed): ?array
    {
        $relation = Illuminate\Database\Eloquent\Relations\Relation::noConstraints(static fn()=>(new $class)->$name());
        if (!$relation instanceof Illuminate\Database\Eloquent\Relations\MorphTo) throw new NoRust("it loads $name");
        $m = $this->models[$class];
        $read = fn(string $column)=>$this->ofRow(new E\PropertyFetch(new E\Variable('row'), $column), ['row'=>[$held==='self' ? "model:$class" : "row:$class",$held]]);
        [$kind, $key] = [$read($relation->getMorphType()),$read($relation->getForeignKeyName())];
        $by = ['Uuid'=>'by_uuid','i64'=>'by_id'][ltrim(substr($key[0], 7), '?')] ?? throw new NoRust("it loads $name");
        $some = static fn(array $one)=>str_starts_with($one[0], 'column:?') ? $one[1] : "Some({$one[1]})";
        return ['?morphable',"match ({$some($kind)}, {$some($key)}) { (Some(kind), Some(key)) => crate::models::Morphable::$by(&kind, key, ".($trashed ? 'true' : 'false').').await?, _ => None }'];
    }

    // The tests that only these bodies make, or null.
    private function test(E $x, array $scope): ?string
    {
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['isDirty','trashed'], true) && ($on=$this->held($x->var, $scope))) {
            [$class, $held] = $on; $m = $this->models[$class];
            if ((string)$x->name==='trashed') { $deleted = $m['fields'][$m['soft'] ?: throw new NoRust('it calls trashed()')]; return $held==='self' ? 'self.'.self::ident($deleted['field']).'.is_some()' : "draft.get({$m['name']}::".self::ident($deleted['field']).').is_some_and(Option::is_some)'; }
            if (!$x->args) throw new NoRust('it asks whether anything changed');
            $columns = array_filter((array)$this->constant($x->args[0]->value), static fn($one)=>isset($m['fields'][$one]));
            return $columns ? '('.implode(' || ', array_map(static fn($one)=>$held==='self' ? "changes.has({$m['name']}::".self::ident($m['fields'][$one]['field']).')' : "draft.get({$m['name']}::".self::ident($m['fields'][$one]['field']).').is_some()', $columns)).')' : 'false';
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='array_key_exists' && $x->args[1]->value instanceof E\MethodCall && (string)$x->args[1]->value->name==='getAttributes' && ($on=$this->held($x->args[1]->value->var, $scope))) {
            $field = $this->models[$on[0]]['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
            return $on[1]==='self' ? 'true' : "draft.get({$this->models[$on[0]]['name']}::".self::ident($field['field']).').is_some()';
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array($test=class_basename((string)$x->name), ['blank','filled'], true)) {
            [$type, $value] = $this->typed($x->args[0]->value, $scope);
            if (!str_starts_with($type, 'column:?')) throw new NoRust("$test() of a $type");
            return ($test==='filled' ? '!' : '').$value.($type==='column:?String' ? '.is_none_or(|text| text.trim().is_empty())' : '.is_none()');
        }
        $kind = function (E $x) use ($scope): ?array {
            if (!$x instanceof E\Instanceof_ || !$x->class instanceof Node\Name || !$x->expr instanceof E\Variable || ($scope[$x->expr->name][0] ?? '')!=='?morphable' || !isset($this->models[(string)$x->class])) return null;
            return [$scope[$x->expr->name][1],$this->models[(string)$x->class]['name'],$x->expr->name,(string)$x->class];
        };
        if ($found = $kind($x)) return "matches!(&{$found[0]}, Some(crate::models::Morphable::{$found[1]}(_)))";
        if ($x instanceof E\BinaryOp\BooleanAnd && ($found=$kind($x->left))) return "{$found[0]}.as_ref().is_some_and(|one| match one { crate::models::Morphable::{$found[1]}(found) => ".$this->condition_($x->right, [$found[2]=>['model:'.$found[3],'found']]+$scope).', _ => false })';
        return null;
    }
}
