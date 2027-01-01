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
        if (!class_exists($class) || !$this->mine($class)) throw new NoRust("an observer of a package: $class");
        $method = $this->parse((new ReflectionClass($class))->getFileName())[$name] ?? throw new NoRust("an observer: $listener");
        $this->self = $class;
        return $this->bodies($m, $method->stmts, $method->params[0]->var->name ?? throw new NoRust('it receives no model'), $event);
    }

    private function bodies(array $m, array $statements, string $row, string $event): array
    {
        $this->alone = $this->unlocked = false; $this->absent = []; $this->logs = $this->cached = false;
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
            // if ($contact->addresses()->doesntExist()) $contact->addresses()->save(Address::factory()->make());
            if ((string)$call->name==='afterCreating' && $does instanceof E\Closure && count($does->stmts)===1 && ($only=$does->stmts[0]) instanceof T\If_ && !$only->else && $only->cond instanceof E\MethodCall && (string)$only->cond->name==='doesntExist' && count($only->stmts)===1
                && ($save=$only->stmts[0]->expr ?? null) instanceof E\MethodCall && (string)$save->name==='save' && $save->var instanceof E\MethodCall && $only->cond->var instanceof E\MethodCall && (string)$save->var->name===(string)$only->cond->var->name
                && ($child=$save->args[0]->value) instanceof E\MethodCall && (string)$child->name==='make' && !$child->args && $child->var instanceof E\StaticCall && (string)$child->var->name==='factory') {
                foreach ($m['relations'] as $relation) if ($relation['name']===(string)$save->var->name && $relation['model']===(string)$child->var->class && str_starts_with($relation['type'] ?? '', 'HasMany<')) { $m['after'][] = [self::ident($relation['field']),$relation['model']]; continue 2; }
            }
            if ((string)$call->name!=='afterMaking') { $this->skip($m['class'], 'state', 'configure', 'PHP runs it on every row of this factory: after creating it'); continue; }
            try {
                if (!$does instanceof E\Closure) throw new NoRust('it receives no closure');
                if (!$this->marks($m)) throw new NoRust('its table has no created_at that marks a row of the factory');
                $this->alone = false; $this->uses = [];
                $rust = $this->deeds($does->stmts, [$does->params[0]->var->name=>['row:'.$m['class'],'draft']]);
                $making[] = [$rust,[...$this->wanted,...$this->uses]];
            } catch (Throwable $e) {
                // PHP completes the rows itself, where it runs their events.
                if (getenv('LARAVEL_TEST_MODELS_EVENTS')==='php' && $does instanceof E\Closure && $this->marks($m)) { $making = [['/*PHP*/',[]]]; break; }
                $this->skip($m['class'], 'state', 'configure', 'it completes each row before saving it: '.self::why($e));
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
            $now = self::nowFor($field);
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
        $kept = [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->label, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended];
        [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->unguarded, $this->plain] = [true, false, null, null, [], false, []];
        [$this->gone, $this->from, $this->ended] = [$this->moment==='deleted' ? ['row'=>true] : [], [], []];
        try {
            $rust = $this->labelled(fn()=>$this->acts($this->inPlace($statements), $scope));
            // Faker is there only inside faker().
            if (preg_match('/(?<![\w:|])fake\b(?!::)/', (string)preg_replace('/crate::fake::faker\(\|fake\| (?:[^()]|(\((?:[^()]|(?1))*\)))*\)/', '', $rust))) throw new NoRust('a random value');
            $this->wanted = $this->needs;
            return $rust;
        } finally {
            [$this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->label, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended] = $kept;
        }
    }

    private bool $cached = false;

    // Cache::forget(...), Cache::tags(...)->flush() and cache()->forget(...).
    private function forgets(E $x): bool
    {
        if (!$x instanceof E\MethodCall && !$x instanceof E\StaticCall || !$x->name instanceof Node\Identifier || !in_array((string)$x->name, ['forget','flush','delete','deleteMultiple'], true)) return false;
        for ($on=$x;$on instanceof E\MethodCall;$on=$on->var) if ($on!==$x && !in_array((string)($on->name instanceof Node\Identifier ? $on->name : ''), ['tags','store','driver'], true)) return false;
        return $on instanceof E\StaticCall && $on->class instanceof Node\Name && class_basename((string)$on->class)==='Cache' && ($on===$x || in_array((string)$on->name, ['tags','store','driver'], true)) || $on instanceof E\FuncCall && $on->name instanceof Node\Name && class_basename((string)$on->name)==='cache' && !$on->args;
    }

    private bool $logs = false;
    private array $absent = [];    // what it asks the container for, and only a request puts there

    // auth()->user(), Auth::id(), Filament::auth()->user(), auth('web')->check() and request()->user().
    private function login(E $x, array $names): bool
    {
        if (!$x instanceof E\MethodCall && !$x instanceof E\StaticCall && !$x instanceof E\NullsafeMethodCall || !$x->name instanceof Node\Identifier || !in_array((string)$x->name, $names, true)) return false;
        if ($x instanceof E\StaticCall) return $x->class instanceof Node\Name && class_basename((string)$x->class)==='Auth';
        $on = $x->var;
        if (($on instanceof E\MethodCall || $on instanceof E\StaticCall) && $on->name instanceof Node\Identifier && in_array((string)$on->name, ['guard','auth'], true)) return $on instanceof E\StaticCall ? $on->class instanceof Node\Name && in_array(class_basename((string)$on->class), ['Auth','Filament'], true) : $on->var instanceof E\FuncCall && $on->var->name instanceof Node\Name && in_array(class_basename((string)$on->var->name), ['auth','filament'], true);
        return $on instanceof E\FuncCall && $on->name instanceof Node\Name && (class_basename((string)$on->name)==='auth' || class_basename((string)$on->name)==='request' && (string)$x->name==='user' && !$on->args);
    }

    // What a hook does otherwise than Eloquent goes to the report.
    private function differs(string $class, string $event, string $what): void
    {
        if ($this->alone) $this->skip($class, 'difference', $event, "$what asks who is logged in, and here nobody is: give that column");
        foreach (array_keys($this->absent) as $one) $this->skip($class, 'difference', $event, "$what asks ".(str_contains($one, '::') ? "`$one`, which nothing has set here" : "whether the application has `$one`, which only a request gives: here it has not"));
        if ($this->cached) $this->skip($class, 'difference', $event, "$what takes something from the cache, and here it does not");
        if ($this->logs) $this->skip($class, 'difference', $event, "$what writes to the log, and here it does not");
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
        $rust = ''; $changed = self::changes($statements, $scope);
        $statements = $this->named($statements, $scope);
        foreach ($statements as $at=>$statement) {
            if ($statement instanceof T\Nop) continue;
            if ($statement instanceof T\Return_ && $statement->expr) { $rust .= $this->act($statement->expr, $scope, $changed); $statement = new T\Return_; }
            $this->exits = true;
            if ($statement instanceof T\Return_) return $rust.'break '.$this->label[array_key_last(array_filter($this->label, static fn($one)=>str_starts_with($one, "'done")))].'; ';
            if ($statement instanceof T\Continue_) {
                $turns = array_values(array_filter($this->label, static fn($one)=>str_starts_with($one, "'turn")));
                return $rust.'break '.($turns[count($turns)-($statement->num->value ?? 1)] ?? throw new NoRust('a continue of a loop that is not here')).'; ';
            }
            $this->exits = false;
            if ($statement instanceof T\If_) {
                $else = $statement->else->stmts ?? [];
                foreach (array_reverse($statement->elseifs) as $more) $else = [new T\If_($more->cond, ['stmts'=>$more->stmts,'else'=>$else ? new T\Else_($else) : null])];
                $known = $this->folded($statement->cond, $scope);
                if ($known!==null) return $rust.$this->acts([...($known ? $statement->stmts : $else),...array_slice($statements, $at+1)], $scope);
                $narrow = $this->narrowed($statement->cond, $scope);
                $on = $statement->cond instanceof E\BinaryOp ? $statement->cond->left : null;
                $inner = $scope; [$gone, $from] = [$this->gone, $this->from];
                $then = $this->branch($statement->stmts, $inner); $leaves = $this->exits;
                // if ($x === null) return; leaves an $x that is there.
                if ($narrow && !$narrow[2] && !$else && $on instanceof E\Variable && $leaves) {
                    $local = $this->local($on->name, $scope); $value = $scope[$on->name][1]; $own = null;
                    // A row goes on being the one that has the name, for whoever gave it too.
                    if ($this->moment!==null && str_starts_with($scope[$on->name][0], '?model:')) {
                        if (!preg_match('/^((?:r#)?\w+)(?:\.clone\(\))?$/', $value, $own)) throw new NoRust('it asks whether a row is there that has no name');
                        // Another row that a branch or a loop gives to that name would not be there after it.
                        $nested = array_filter(array_slice($statements, $at+1), static fn($one)=>!($one instanceof T\Expression && $one->expr instanceof E\Assign));
                        foreach ((new NodeFinder)->findInstanceOf($nested, E\Assign::class) as $set) if ($set->var instanceof E\Variable && $set->var->name===$on->name) throw new NoRust("it gives \${$on->name} another row once it is known to be there");
                        $local = $own[1]; $value = $local.(in_array($local, $this->fixed, true) ? '.as_ref()' : '.as_mut()');
                    }
                    $rust .= 'let Some('.(!$own && isset($changed[$on->name]) ? 'mut ' : '')."$local) = $value else { $then}; ";
                    $kind = $narrow[1][$on->name][0];
                    $there = [$kind, in_array($kind, ['int','bool','uuid','float'], true) ? $local : "$local.clone()",isset($own),isset($this->outer[$on->name]) ? [null] : []];
                    // The same row under another name is there too.
                    if ($own) foreach ($scope as $other=>$one) if (str_starts_with($one[0], '?model:') && preg_replace('/\.clone\(\)$/', '', $one[1])===$local) $scope[$other] = $there;
                    $scope[$on->name] = $there;
                    continue;
                }
                $condition = $this->condition_($statement->cond, $scope);
                $inner = $scope; $other = '';
                if ($else) {
                    // It begins with what was known before the first one.
                    [$first, $names, $this->gone, $this->from] = [$this->gone, $this->from, $gone, $from];
                    $other = $this->branch($else, $inner);
                    $this->join($first, $names);
                }
                $rust .= "if $condition { $then}".($else ? " else { $other}" : '').' ';
                continue;
            }
            if ($statement instanceof T\Foreach_) {
                if ($this->moment!==null && !$this->quietly($statement->expr) && $statement->valueVar instanceof E\Variable && !$statement->keyVar) { $rust .= $this->loop($statement->expr, $statement->valueVar->name, $statement->stmts, $scope); continue; }
                $list = $this->quietly($statement->expr)[0] ?? throw new NoRust('a loop over a list that is not constant');
                if (!is_array($list) || count($list)>12) throw new NoRust('a loop over a list that is not constant');
                foreach ($list as $key=>$value) {
                    $inner = $scope;
                    if ($statement->keyVar) $inner[$statement->keyVar->name] = ['const',$key];
                    $inner[$statement->valueVar->name] = ['const',$value];
                    $ended = $this->ended; $this->ended = [];
                    $outer = $this->outer; $this->outer = $scope;
                    try { $rust .= $this->turn(fn()=>$this->acts($statement->stmts, $inner)); } finally { $this->outer = $outer; }
                    // A turn that left early may have deleted it too.
                    $this->gone += $this->ended; $this->ended += $ended;
                }
                continue;
            }
            // try { ... } catch (Throwable) { ... }
            if ($statement instanceof T\TryCatch) {
                $catch = $statement->catches[0] ?? null;
                if ($statement->finally || count($statement->catches)!==1 || !in_array((string)$catch->types[0], ['Throwable','Exception'], true)) throw new NoRust('a try with a finally or an exception of its own');
                $inner = $scope; $ended = $this->ended; $this->ended = []; $tried = $this->branch($statement->stmts, $inner);
                // A throw ends the try alone.
                $this->gone += $this->ended; $this->ended += $ended;
                if (str_contains($tried, "break '") || str_contains($tried, 'return Ok')) throw new NoRust('it returns inside a try');
                $inner = $scope;
                $caught = $this->branch($catch->stmts, $inner);
                $rust .= "let tried: laravel::Result<()> = async { {$tried}Ok(()) }.await; ".($caught==='' ? 'drop(tried); ' : "if tried.is_err() { $caught} ");
                continue;
            }
            if (!$statement instanceof T\Expression) throw new NoRust('a '.basename(str_replace('\\', '/', $statement::class)));
            $rust .= $this->act($statement->expr, $scope, $changed);
            if ($statement->expr instanceof E\Throw_) { $this->exits = true; return $rust; }
        }
        $this->exits = false;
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
        return str_starts_with($type, 'model:') && ($rust==='self' || $this->moment!==null && preg_match('/^(?:r#)?\w+$/', $rust=preg_replace('/\.clone\(\)$/', '', $rust))) ? [substr($type, 6),$rust] : null;
    }

    private function act(E $x, array &$scope, array $changed): string
    {
        // What it takes from the cache is not in the cache of the application in Rust.
        if ($this->forgets($x)) { $this->cached = true; return ''; }
        // What it logs is in no table: the report says that it is not written.
        if (($x instanceof E\StaticCall && $x->class instanceof Node\Name && class_basename((string)$x->class)==='Log' || $x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array(class_basename((string)$x->name), ['report','logger','info'], true)
            || $x instanceof E\MethodCall && $x->var instanceof E\FuncCall && $x->var->name instanceof Node\Name && class_basename((string)$x->var->name)==='logger')) { $this->logs = true; return ''; }
        if ($x instanceof E\Throw_) return 'return Err('.$this->refusal($x->expr, $scope).'); ';
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array($test=class_basename((string)$x->name), ['abort_if','abort_unless'], true)) {
            $condition = $this->condition_($x->args[0]->value, $scope);
            $status = $this->constant($x->args[1]->value);
            return 'if '.($test==='abort_if' ? $condition : "!($condition)").' { return Err('.(isset($x->args[2]) ? "laravel::abort_with($status, ".quote((string)$this->constant($x->args[2]->value)).')' : "laravel::abort($status)").'); } ';
        }
        if (($x instanceof E\Assign || $x instanceof E\AssignOp\Coalesce) && $x->var instanceof E\PropertyFetch && $x->var->name instanceof E && ($known=$this->typed($x->var->name, $scope)) && $known[0]==='const' && is_string($known[1])) $x = $x instanceof E\Assign ? new E\Assign(new E\PropertyFetch($x->var->var, new Node\Identifier($known[1])), $x->expr) : new E\AssignOp\Coalesce(new E\PropertyFetch($x->var->var, new Node\Identifier($known[1])), $x->expr);
        if ($this->moment!==null && ($found=$this->does($x, $scope))!==null) return $found;
        // $row->column = ..., $row->column ??= ..., $row->setAttribute('column', ...) and $row->fill([...]).
        $sets = [];
        if (($x instanceof E\Assign || $x instanceof E\AssignOp\Coalesce) && $x->var instanceof E\PropertyFetch && ($on=$this->held($x->var->var, $scope))) $sets[] = [(string)$x->var->name,$x->expr,$x instanceof E\AssignOp\Coalesce];
        elseif ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($on=$this->held($x->var, $scope))) {
            if ((string)$x->name==='setAttribute') $sets[] = [$this->constant($x->args[0]->value),$x->args[1]->value,false];
            elseif (in_array((string)$x->name, ['fill','forceFill'], true) && $x->args[0]->value instanceof E\Array_) foreach ($x->args[0]->value->items as $item) {
                $name = (string)$this->constant($item?->key ?? throw new NoRust('an unpacked array'));
                if ((string)$x->name==='forceFill' || $this->fillable($this->models[$on[0]], $name)) $sets[] = [$name,$item->value,false];
            }
            elseif (!method_exists($on[0], (string)$x->name) || !$this->open((string)(new ReflectionMethod($on[0], (string)$x->name))->getFileName())) throw new NoRust("it calls {$x->name}()");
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
                    if (!in_array($held, ['draft','self'], true)) throw new NoRust("it sets $name to itself");
                    if ($this->mutates($m, $name)) throw new NoRust("it sets $name to itself");
                    $rust .= $this->write_($m, $field, $held, $this->exact($field, 'json', 'json!('.self::json(json_decode($json)).')'), true);
                    continue;
                }
                [$given, $others] = $this->taken($m, $name, $value, $scope);
                foreach ([$name=>$given]+$others as $to=>$one) {
                    if ($missing && $others) throw new NoRust("it sets $name, whose cast writes other columns, only when it has none");
                    $written = $this->exact($m['fields'][$to], ...$one);
                    $rust .= in_array($held, ['draft','self'], true) ? $this->write_($m, $m['fields'][$to], $held, $written, $missing) : $this->pend($m, $m['fields'][$to], $held, $written, $missing);
                }
            }
            return $rust;
        }
        // Another method of the application, on the same row.
        if ($found = $this->called($x, $scope)) {
            [$class, $method, $args] = $found;
            if ($this->depth>5) throw new NoRust("it calls {$method->name}()");
            self::kept($method->params, $method->stmts ?? []);
            $inner = []; $rust = ''; $pending = $this->pending; $rows = $mine = [];
            $changed = self::changes($method->stmts ?? [], array_flip(array_map(static fn($param)=>$param->var->name, $method->params)));
            // A method of the row itself.
            if ($x instanceof E\MethodCall && $this->held($x->var, $scope)) $inner['this'] = $scope[$x->var->name];
            foreach ($method->params as $at=>$param) {
                $name = $param->var->name; $value = $args[$at] ?? $param->default ?? throw new NoRust("{$method->name}() without an argument");
                // What it gives to its parameter is not for whoever calls it.
                if (isset($changed[$name])) {
                    [$given, $own] = $this->owned($name, $this->typed($value, $scope));
                    if (!isset($own[2])) { $rust .= $given; $inner[$name] = $own; $mine[$name] = true; continue; }
                }
                if ($this->held($value, $scope)) { $inner[$name] = $scope[$value->name]; continue; }
                // The same row, which may not be there.
                if ($value instanceof E\Variable && str_starts_with($scope[$value->name][0] ?? '', '?model:') && preg_match('/^(?:r#)?\w+(?:\.clone\(\))?$/', $scope[$value->name][1])) { $inner[$name] = $scope[$value->name]; continue; }
                [$type, $given] = $this->typed($value, $scope);
                if ($type==='const' || !str_contains((string)(is_string($given) ? $given : ''), '(')) { $inner[$name] = [$type,$given]; continue; }
                $local = self::ident(Str::snake($name)).'_'.(++$this->labels);
                $rust .= 'let '.($this->moment!==null && str_contains($type, 'model:') ? 'mut ' : '')."$local = $given; ";
                if (str_contains($type, 'model:')) { $this->renames($given, $local, $scope, $value, substr($type, strpos($type, 'model:')+6)); $rows[] = $local; }
                $inner[$name] = [$type, in_array($type, ['int','bool','uuid','float'], true) ? $local : "$local.clone()"];
            }
            // Another row, or anything else without a local of its own, is not for the caller's name.
            foreach ($changed as $name=>$_) if (isset($inner[$name]) && !isset($mine[$name]) && !isset($inner[$name][2]) && !in_array(preg_replace('/\.clone\(\)$/', '', (string)$inner[$name][1]), $rows, true)) $inner[$name][2] = true;
            $outer = $this->self; $labels = $this->label; $this->self = $class; $this->label = []; ++$this->depth;
            try {
                $body = $this->within(fn()=>$this->labelled(fn()=>$this->acts($this->inPlace($method->stmts ?? []), $inner)), $scope);
            } finally { [$this->self, $this->label] = [$outer, $labels]; --$this->depth; }
            // What it received ends with it.
            foreach ($rows as $local) if (!isset($this->pending[$local])) $this->forget($local);
            // Its caller has to see the columns that it set and did not save.
            return $rust==='' || $this->pending!==$pending ? $rust.$body : "{ $rust$body} ";
        }
        if ($x instanceof E\Assign && $x->var instanceof E\Variable && ($x->expr instanceof E\BinaryOp\BooleanAnd || $x->expr instanceof E\BinaryOp\BooleanOr || $x->expr instanceof E\BinaryOp\Identical || $x->expr instanceof E\BinaryOp\NotIdentical || $x->expr instanceof E\BooleanNot)) {
            $local = $this->local($x->var->name, $scope); $condition = $this->condition_($x->expr, $scope);
            if (isset($changed[$x->var->name])) throw new NoRust('a condition that changes');
            $scope[$x->var->name] = ['bool',$local];
            return "let $local = $condition; ";
        }
        try {
            return $this->statement($x, $scope, $changed, 'the observer');
        } catch (NoRust $e) {
            throw $e->getMessage()==='it calls the observer()' ? new NoRust(Illuminate\Support\Str::limit(preg_replace('/\s+/', ' ', (new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($x)), 90)) : $e;
        }
    }

    // A column of the row that a hook is about to write. Its mutator runs here, as those of what was given ran before.
    private function write_(array $m, array $field, string $held, string $written, bool $missing): string
    {
        if ($this->mutates($m, $field['column'])) {
            $one = "{$m['name']}::".self::ident($field['field']); $type = $field['nullable'] ? "Option<{$field['type']}>" : $field['type'];
            $sets = '';
            foreach ($m['setters'][$field['column']] as $to=>$stored) { $to = self::ident($m['fields'][$to]['field']); $sets .= $held==='self' ? "self.$to = $stored; " : "draft.set({$m['name']}::$to, $stored); "; }
            $test = $held==='self' ? ($field['nullable'] ? 'self.'.self::ident($field['field']).'.is_none()' : 'false') : "draft.get($one).".($field['nullable'] ? 'is_none_or(Option::is_none)' : 'is_none()');
            return ($missing ? "if $test " : '')."{ let value: $type = $written; $sets} ";
        }
        $column = "{$m['name']}::".self::ident($field['field']); $own = 'self.'.self::ident($field['field']);
        if ($held==='self') return $missing ? ($field['nullable'] ? "if $own.is_none() { $own = $written; } " : '') : "$own = $written; ";
        return $missing ? "if draft.get($column).".($field['nullable'] ? 'is_none_or(Option::is_none)' : 'is_none()')." { let value = $written; draft.set($column, value); } " : "{ let value = $written; draft.set($column, value); } ";
    }

    // [class, method, arguments] of $this->method(), $this->service->method(), app(Service::class)->method() and Service::method().
    private function called(E $x, array $scope): ?array
    {
        if (!$x instanceof E\MethodCall && !$x instanceof E\StaticCall || !$x->name instanceof Node\Identifier) return null;
        $row = $x instanceof E\MethodCall ? $this->held($x->var, $scope) : null;
        $class = $row ? $row[0] : ($x instanceof E\StaticCall ? ($x->class instanceof Node\Name ? (in_array((string)$x->class, ['self','static'], true) ? $this->self : (string)$x->class) : null) : $this->service($x->var));
        $name = (string)$x->name;
        // A static method that the application gives to a model is no query.
        $static = $x instanceof E\StaticCall && $class && isset($this->models[$class]) && method_exists($class, $name) && ($own=new ReflectionMethod($class, $name))->isStatic() && $own->getFileName() && $this->own($own->getFileName());
        if (!$class || !$row && !$static && isset($this->models[$class]) || !class_exists($class) || !method_exists($class, $name)) return null;
        $method = new ReflectionMethod($class, $name);
        if (!$method->getFileName() || !$this->open($method->getFileName())) return null;
        // A relation is what a query starts from.
        if ($row && ($type=$method->getReturnType()) instanceof ReflectionNamedType && is_a($type->getName(), Illuminate\Database\Eloquent\Relations\Relation::class, true)) return null;
        $node = $this->methods($class, true)[$name] ?? null;
        $args = [];
        foreach ($x->args as $at=>$arg) {
            if (!$arg instanceof Node\Arg || $arg->unpack) throw new NoRust('an unpacked argument');
            if ($arg->name) { foreach ($node->params as $place=>$param) if ($param->var->name===(string)$arg->name) $args[$place] = $arg->value; } else $args[$at] = $arg->value;
        }
        return $node ? [$row ? $class : $method->getDeclaringClass()->name,$node,$args] : null;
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
        if ($found = $this->known($x, $scope)) return $found;
        // $model::method() of a variable that holds a model.
        if ($x instanceof E\StaticCall && $x->class instanceof E\Variable && ($on=$this->held($x->class, $scope))) return $this->ofRow(new E\StaticCall(new Node\Name\FullyQualified($on[0]), $x->name, $x->args), $scope);
        if ($this->login($x, ['user','id'])) { $this->alone = true; return ['const',null]; }
        if ($this->login($x, ['check','guest','hasUser'])) { $this->alone = true; return ['const',(string)$x->name==='guest']; }
        // What a request leaves in the container is not there when a row is created by itself.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='bound' && $x->var instanceof E\FuncCall && $x->var->name instanceof Node\Name && class_basename((string)$x->var->name)==='app' && !$x->var->args && is_string($bound=$this->quietly($x->args[0]->value)[0] ?? null)) {
            if (!($is=app()->bound($bound))) $this->absent[$bound] = true;
            return ['const',$is];
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && !$x->args && ($on=$this->held($x->var, $scope))) {
            if ((string)$x->name==='getKeyName') return ['const',$this->models[$on[0]]['model']->getKeyName()];
            if ((string)$x->name==='getTable') return ['const',$this->models[$on[0]]['table']];
        }
        if ($x instanceof E\BinaryOp\Coalesce && $x->right instanceof E\Throw_) {
            [$type, $value] = $this->typed($x->left, $scope);
            $maybe = $type[0]==='?' ? substr($type, 1) : (str_starts_with($type, 'column:?') ? 'column:'.substr($type, 8) : null);
            return $maybe===null ? [$type,$value] : [$maybe,"$value.ok_or_else(|| ".$this->refusal($x->right->expr, $scope).')?'];
        }

        if ($x instanceof E\ClassConstFetch && $x->class instanceof E\Variable && (string)$x->name==='class' && ($on=$this->held($x->class, $scope))) return ['const',$on[0]];
        if ($x instanceof E\BinaryOp\Coalesce && $x->left instanceof E\ArrayDimFetch && $x->left->dim && is_array($list=$this->quietly($x->left->var)[0] ?? null)) {
            [$type, $key] = $this->typed($x->left->dim, $scope);
            if ($type==='const' && (is_string($key) || is_int($key))) return isset($list[$key]) ? ['const',$list[$key]] : $this->typed($x->right, $scope);
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='getKey' && ($on=$this->held($x->var, $scope))) return $this->ofRow(new E\PropertyFetch($x->var, $this->models[$on[0]]['key']), $scope);
        $name = $x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier ? (string)$x->name : ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='getAttribute' ? $this->constant($x->args[0]->value) : null);
        // $this->options['name'] of a list that is known.
        if ($x instanceof E\ArrayDimFetch && $x->dim && ($x->var instanceof E\PropertyFetch || $x->var instanceof E\ArrayDimFetch) && ($list=$this->ofRowQuietly($x->var, $scope)) && $list[0]==='const' && is_array($list[1]) && ($key=$this->typed($x->dim, $scope)) && $key[0]==='const' && (is_string($key[1]) || is_int($key[1]))) return array_key_exists($key[1], $list[1]) ? ['const',$list[1][$key[1]]] : null;
        if ($x instanceof E\BinaryOp\Coalesce && $x->left instanceof E\ArrayDimFetch && $x->left->dim && ($list=$this->ofRowQuietly($x->left->var, $scope)) && $list[0]==='const' && is_array($list[1])) return ($found=$this->ofRow($x->left, $scope)) && $found!==['const',null] ? $found : $this->typed($x->right, $scope);
        // $model->$column of a name that is known.
        if ($x instanceof E\PropertyFetch && $x->name instanceof E && ($known=$this->typed($x->name, $scope)) && $known[0]==='const' && is_string($known[1])) return $this->ofRow(new E\PropertyFetch($x->var, new Node\Identifier($known[1])), $scope) ?? $this->typed(new E\PropertyFetch($x->var, new Node\Identifier($known[1])), $scope);
        // A property of the class, and not of the row: what it is born with.
        if ($name!==null && $x instanceof E\PropertyFetch && $x->var instanceof E\Variable && ($of=($on=$this->held($x->var, $scope)) ? $on[0] : ($x->var->name==='this' && !isset($scope['this']) ? $this->self : null)) && property_exists($of, $name) && !isset($this->models[$of]['fields'][$name]) && !($property=new ReflectionProperty($of, $name))->isPromoted() && ($property->hasDefaultValue() || isset($this->models[$of]))) {
            $value = isset($this->models[$of]) ? $property->getValue($this->models[$of]['model']) : $property->getDefaultValue();
            if (!isset($this->models[$of])) $this->absent["$of::\$$name"] = true;
            if ($value===null || is_scalar($value) || is_array($value)) return ['const',$value];
        }
        if ($name!==null && ($on=$this->held($x->var, $scope))) {
            [$class, $held] = $on; $m = $this->models[$class];
            if ($name==='exists' && !isset($m['fields']['exists'])) return ['const',$held!=='draft'];
            if ($shown=$this->shown($m, $name, $held==='draft' ? null : $held)) return !empty($this->pending[$held]) ? throw new NoRust("it reads $name, which an accessor computes, before saving the row") : $shown;
            if (!isset($m['fields'][$name]) && ($relation=$this->built($class)[$name] ?? null) instanceof Illuminate\Database\Eloquent\Relations\Relation && self::defaulted($relation)) throw new NoRust("it reads $name, which gives a default when there is none");
            if (!isset($m['fields'][$name])) return method_exists($class, $name) ? $this->owner($class, $name, $held, false) : (isset($x->var->name) && $x instanceof E\MethodCall ? ['const',null] : null);
            $field = $m['fields'][$name];
            // What it has set and not saved yet.
            if (isset($this->pending[$held][$name]) && $this->mutates($m, $name)) throw new NoRust("it reads $name before saving it, which has a mutator");
            if (isset($this->pending[$held][$name])) return ['column:'.($field['nullable'] ? '?' : '').$field['type'],$this->showsDay($m, $field, $this->pending[$held][$name].'.clone()', $field['nullable'])];
            if ($held!=='draft') return ['column:'.($field['nullable'] ? '?' : '').$field['type'],$this->showsDay($m, $field, "$held.".self::ident($field['field']).'.clone()', $field['nullable'])];
            return ['column:?'.$field['type'],$this->showsDay($m, $field, "draft.get({$m['name']}::".self::ident($field['field']).').cloned()'.($field['nullable'] ? '.flatten()' : ''), true)];
        }
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($on=$this->held($x->var, $scope)) && $on[1]==='draft') {
            $m = $this->models[$on[0]];
            if ((string)$x->name==='getMorphClass') return ['const',$m['model']->getMorphClass()];
        }
        // $company->uuid of a company that may not be there.
        if ($x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && $x->var instanceof E\Variable && str_starts_with($scope[$x->var->name][0] ?? '', '?model:') && ($field=$this->models[substr($scope[$x->var->name][0], 7)]['fields'][(string)$x->name] ?? null) && !$this->shown($this->models[substr($scope[$x->var->name][0], 7)], (string)$x->name, null))
            return ['column:?'.$field['type'],$this->showsDay($this->models[substr($scope[$x->var->name][0], 7)], $field, preg_replace('/\.clone\(\)$/', '', $scope[$x->var->name][1]).'.as_ref().'.($field['nullable'] ? 'and_then' : 'map').'(|row| row.'.self::ident($field['field']).'.clone())', true)];
        // $row->entityable()->withoutGlobalScopes()->first()
        if ($x instanceof E\MethodCall && (string)$x->name==='first' && !$x->args) {
            $asked = [];
            for ($at=$x->var;$at instanceof E\MethodCall && in_array((string)$at->name, ['withoutGlobalScopes','withTrashed'], true);$at=$at->var) $asked[] = $at;
            if ($at instanceof E\MethodCall && !$at->args && ($on=$this->held($at->var, $scope))) {
                // morphTo() has a withTrashed() of its own, which takes no argument. That of a query leaves its condition whatever comes after it.
                $morphs = Illuminate\Database\Eloquent\Relations\Relation::noConstraints(static fn()=>method_exists($on[0], (string)$at->name) ? (new $on[0])->{(string)$at->name}() : null) instanceof Illuminate\Database\Eloquent\Relations\MorphTo;
                $asks = array_map(fn($one)=>$this->trashing((string)$one->name, $morphs && (string)$one->name==='withTrashed' ? [] : $one->args, false), $asked);
                $left = array_filter($asked, fn($one, $key)=>(string)$one->name==='withTrashed' && !$asks[$key], ARRAY_FILTER_USE_BOTH);
                return $this->owner($on[0], (string)$at->name, $on[1], !$left && in_array(true, $asks, true));
            }
        }
        // $row->status->isOpen() of a column that must be there.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && ($x->var instanceof E\PropertyFetch && $this->held($x->var->var, $scope) || $x->var instanceof E\Variable && str_starts_with($scope[$x->var->name][0] ?? '', 'column:?')) && ($found=$this->typed($x->var, $scope)) && str_starts_with($found[0], 'column:?') && in_array(substr($found[0], 8), $this->enums, true))
            return $this->typed(new E\MethodCall(new E\Variable('its value'), $x->name, $x->args), ['its value'=>['column:'.substr($found[0], 8),"$found[1].ok_or_else(|| laravel::Error::msg(".quote("a null for `".$x->var->name."`").'))?']]+$scope);
        // $this->service->method() that returns something.
        if (($x instanceof E\MethodCall || $x instanceof E\StaticCall) && !($x instanceof E\MethodCall && $x->var instanceof E\Variable && $x->var->name==='this') && ($found=$this->called($x, $scope))) {
            [$class, $method, $args] = $found;
            return $this->inlined($class, (string)$method->name, $args, $scope);
        }
        return null;
    }

    // Whether PHP gives a model of its own for a relation that finds none. Only some relations can.
    private static function defaulted(Illuminate\Database\Eloquent\Relations\Relation $relation): bool
    {
        return property_exists($relation, 'withDefault') && (new ReflectionProperty($relation, 'withDefault'))->getValue($relation);
    }

    // The model that a polymorphic relation of the row names.
    private function owner(string $class, string $name, string $held, bool $trashed): ?array
    {
        $relation = Illuminate\Database\Eloquent\Relations\Relation::noConstraints(static fn()=>(new $class)->$name());
        $m = $this->models[$class];
        if ($relation instanceof Illuminate\Database\Eloquent\Relations\BelongsTo && !$relation instanceof Illuminate\Database\Eloquent\Relations\MorphTo && $held==='draft') {
            // The parent of a row that is not there yet, by the key that it is given.
            $parent = $this->models[$relation->getRelated()::class] ?? throw new NoRust("it loads $name");
            [$foreign, $owner] = [$m['fields'][$relation->getForeignKeyName()] ?? null,$parent['fields'][$relation->getOwnerKeyName()] ?? null];
            if (!$foreign || !$owner || $foreign['type']!==$owner['type'] || $relation->getQuery()->getQuery()->wheres) throw new NoRust("it loads $name");
            $soft = $parent['soft'] && !$trashed && !in_array(Illuminate\Database\Eloquent\SoftDeletingScope::class, $relation->getQuery()->removedScopes(), true) ? " & {$parent['name']}::".self::ident($parent['fields'][$parent['soft']]['field']).'.is_null()' : '';
            return ['?model:'.$parent['class'],"match draft.get({$m['name']}::".self::ident($foreign['field']).').cloned()'.($foreign['nullable'] ? '.flatten()' : '')." { Some(key) => ".$this->beside($m, $parent, 'draft', "crate::models::{$parent['name']}::query()").".filter({$parent['name']}::".self::ident($owner['field']).".eq(key)$soft).first().await?, None => None }"];
        }
        if (!$relation instanceof Illuminate\Database\Eloquent\Relations\MorphTo) return $held==='draft' ? throw new NoRust("it loads $name") : null;
        $read = fn(string $column)=>$this->ofRow(new E\PropertyFetch(new E\Variable('row'), $column), ['row'=>[$held!=='draft' ? "model:$class" : "row:$class",$held]]);
        [$kind, $key] = [$read($relation->getMorphType()),$read($relation->getForeignKeyName())];
        $by = $this->morphBy($relation, ltrim(substr($key[0], 7), '?')) ?? throw new NoRust("it loads $name");
        $some = static fn(array $one)=>str_starts_with($one[0], 'column:?') ? $one[1] : "Some({$one[1]})";
        return ['?morphable',"match ({$some($kind)}, {$some($key)}) { (Some(kind), Some(key)) => crate::models::Morphable::$by(&kind, key, ".($trashed ? 'true' : 'false').$this->at($m, $held).').await?, _ => None }'];
    }

    // What PHP takes for true, of a value whose type says it.
    private function truth(E $x, array $scope): ?string
    {
        [$type, $value] = $this->typed($x, $scope);
        if ($type==='const') return $value ? 'true' : 'false';
        if (!is_string($value)) return null;
        $maybe = $type[0]==='?' || str_starts_with($type, 'column:?');
        $kind = str_starts_with($type, 'column:') ? substr($type, $maybe ? 8 : 7) : ltrim($type, '?');
        $kind = ['String'=>'str','bool'=>'bool','i64'=>'int','i32'=>'int','i16'=>'int'][$kind] ?? $kind;
        $test = match (true) {
            $kind==='str'=>'!one.is_empty() && one != "0"', $kind==='bool'=>'one', in_array($kind, ['int','place'], true)=>'one != 0', $kind==='float'=>'one != 0.0',
            str_starts_with($kind, 'model:') || in_array($kind, ['Uuid','uuid','Timestamp','Date','zoned'], true) || str_starts_with($kind, 'enum:') || in_array($kind, $this->enums, true)=>null,
            default=>throw new NoRust("whether a $kind is empty"),
        };
        if ($maybe) return $test===null ? preg_replace('/\.clone\(\)$/', '', $value).'.is_some()' : "($value).is_some_and(|one| $test)";
        return $test===null ? 'true' : ($kind==='bool' ? $value : "{ let one = $value; $test }");
    }

    // The tests that only these bodies make, or null.
    private function test(E $x, array $scope): ?string
    {
        if ($this->moment==='method' && $x instanceof E\MethodCall && $x->name instanceof Node\Identifier && (string)$x->name==='isDirty') throw new NoRust('it asks isDirty(), which a row does not know here');
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='is_null' && count($x->args)===1) $x = new E\BinaryOp\Identical($x->args[0]->value, new E\ConstFetch(new Node\Name('null')));
        if ($found = $this->known($x, $scope)) return $found[0]==='const' ? ($found[1] ? 'true' : 'false') : ($found[0]==='bool' ? $found[1] : null);
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && in_array((string)$x->name, ['isDirty','trashed'], true) && ($on=$this->held($x->var, $scope))) {
            [$class, $held] = $on; $m = $this->models[$class];
            if ((string)$x->name==='isDirty' && !in_array($held, ['draft','self','row'], true)) throw new NoRust('it asks isDirty() of another row');
            if ((string)$x->name==='trashed') { $deleted = $m['fields'][$m['soft'] ?: throw new NoRust('it calls trashed()')]; return $held!=='draft' ? "$held.".self::ident($deleted['field']).'.is_some()' : "draft.get({$m['name']}::".self::ident($deleted['field']).').is_some_and(Option::is_some)'; }
            if (!$x->args) throw new NoRust('it asks whether anything changed');
            $columns = array_filter((array)$this->constant($x->args[0]->value), static fn($one)=>isset($m['fields'][$one]));
            return $columns ? '('.implode(' || ', array_map(static fn($one)=>$held==='self' ? "changes.has({$m['name']}::".self::ident($m['fields'][$one]['field']).')' : "draft.get({$m['name']}::".self::ident($m['fields'][$one]['field']).').is_some()', $columns)).')' : 'false';
        }
        // Whether a value is there and is not empty, as PHP takes it.
        if ($x instanceof E\Empty_) return ($found=$this->truth($x->expr, $scope))===null ? null : "!($found)";
        if ($x instanceof E\Isset_ && count($x->vars)===1 && ($x->vars[0] instanceof E\PropertyFetch || $x->vars[0] instanceof E\Variable)) {
            [$type, $value] = $this->typed($x->vars[0], $scope);
            return $type==='const' ? ($value===null ? 'false' : 'true') : ($type[0]==='?' || str_starts_with($type, 'column:?') ? preg_replace('/\.clone\(\)$/', '', $value).'.is_some()' : 'true');
        }
        if ($x instanceof E\PropertyFetch || $x instanceof E\Variable || $x instanceof E\NullsafePropertyFetch) return $this->truth($x, $scope);
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='array_key_exists' && $x->args[1]->value instanceof E\MethodCall && (string)$x->args[1]->value->name==='getAttributes' && ($on=$this->held($x->args[1]->value->var, $scope))) {
            $field = $this->models[$on[0]]['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
            return $on[1]!=='draft' ? 'true' : "draft.get({$this->models[$on[0]]['name']}::".self::ident($field['field']).').is_some()';
        }
        if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && in_array($test=class_basename((string)$x->name), ['blank','filled'], true)) {
            [$type, $value] = $this->typed($x->args[0]->value, $scope);
            if (!str_starts_with($type, 'column:?')) throw new NoRust("$test() of a $type");
            $kind = substr($type, 8);
            if ($kind!=='String' && !in_array($kind, ['i16','i32','i64','f32','f64','bool','Decimal','Uuid','Timestamp','Date','Time'], true) && !in_array($kind, $this->enums, true)) throw new NoRust("$test() of a $kind");
            return ($test==='filled' ? '!' : '').$value.($kind==='String' ? '.is_none_or(|text| text.trim().is_empty())' : '.is_none()');
        }
        $kind = function (E $x) use ($scope): ?array {
            if (!$x instanceof E\Instanceof_ || !$x->class instanceof Node\Name || !$x->expr instanceof E\Variable || ($scope[$x->expr->name][0] ?? '')!=='?morphable' || !isset($this->models[(string)$x->class])) return null;
            if (!in_array((string)$x->class, $this->morphs(), true)) throw new NoRust('no polymorphic relation stores '.class_basename((string)$x->class));
            return [$scope[$x->expr->name][1],$this->models[(string)$x->class]['name'],$x->expr->name,(string)$x->class];
        };
        if ($found = $kind($x)) return "matches!(&{$found[0]}, Some(crate::models::Morphable::{$found[1]}(_)))";
        if ($x instanceof E\BinaryOp\BooleanAnd && ($found=$kind($x->left))) return "{$found[0]}.as_ref().is_some_and(|one| match one { crate::models::Morphable::{$found[1]}(".($there=self::fresh($scope)).') => '.$this->condition_($x->right, [$found[2]=>['model:'.$found[3],$there]]+$scope).', _ => false })';
        return null;
    }
}
