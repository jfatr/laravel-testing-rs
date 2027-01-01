<?php
// Scopes that are more than a chain of wheres, as functions from a query to a query, and the relations that
// laravel-rust's own cannot say.
use Illuminate\Database\Eloquent\Relations as R;
use Illuminate\Support\Str;
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;
use PhpParser\NodeFinder;

trait Queries
{
    private array $wheres = [];                 // of each scope being written: how many wheres, and whether one has an `or`
    private string $leaves = 'return query; ';  // how a `return` leaves what is being written

    // Another where of this scope. PHP puts them one after another, where `or` takes in all that came before, and filter() joins them with `and`.
    private function where_(bool $ored = false): void
    {
        [$many, $or] = array_pop($this->wheres) ?? [0,false];
        $this->wheres[] = [$many+1,$or || $ored];
        if ($many && ($or || $ored)) throw new NoRust('an or beside other wheres');
    }

    // Statements whose `return` leaves them alone, and not the function that they are in.
    private function part(Closure $write): string
    {
        [$kept, $label] = [$this->leaves, "'part".(++$this->labels)];
        $this->leaves = "break $label; ";
        try { $rust = $write(); } finally { $this->leaves = $kept; }
        if (str_ends_with($rust, "break $label; ")) $rust = substr($rust, 0, -strlen("break $label; "));
        return str_contains($rust, "break $label;") ? "$label: { $rust} " : $rust;
    }

    // A scope of several statements, with conditions, an order or a limit: it takes the query and gives it back.
    private function filtering(array $m, string $rust, T\ClassMethod $method): string
    {
        $params = $method->params;
        $query = array_shift($params)?->var->name ?? throw new NoRust('no query');
        [$scope, $list, $owned, $defaults] = $this->parameters($params, $method->stmts ?? []);
        [$this->wheres, $this->leaves] = [[[0,false]],'return query; '];
        $body = $this->apart(fn()=>$this->steps($m, $method->stmts ?? [], $query, $scope), $m['class'], (string)$method->name);
        $doc = "    /// Takes the query and gives it back: `$rust($m[name]::query()".str_repeat(', ...', $list ? 1 : 0).")`.\n".($defaults ? '    /// PHP\'s defaults: `'.str_replace("\n", ' ', implode('`, `', $defaults))."`.\n" : '');
        return "$doc    pub fn ".self::ident($rust).'('.implode(', ', ['query: Builder<Self>',...$list]).") -> Builder<Self> {\n$owned        let mut query = query;\n        {$body}query\n    }\n";
    }

    // The statements of a closure or of another scope: what they give to a name that they received ends with them.
    private function its(array $m, array $statements, string $query, array $scope, ?E $closure = null): string
    {
        $outer = $this->outer;
        try { return $this->lent($closure, $statements, $scope, $this->outer).$this->steps($m, $statements, $query, $scope); } finally { $this->outer = $outer; }
    }

    // The statements of a scope, on the local `query`.
    private function steps(array $m, array $statements, string $query, array &$scope): string
    {
        $rust = ''; $changed = self::changes($statements, $scope);
        $inside = function (array $statements, array &$inner) use ($m, $query, &$scope): string {
            $outer = $this->outer; $this->outer = $scope;
            try { return $this->steps($m, $statements, $query, $inner); } finally { $this->outer = $outer; }
        };
        foreach ($statements as $statement) {
            if ($statement instanceof T\Nop) continue;
            if ($statement instanceof T\If_) {
                if ($statement->elseifs) { $else = $statement->else; foreach (array_reverse($statement->elseifs) as $more) $else = new T\Else_([new T\If_($more->cond, ['stmts'=>$more->stmts,'else'=>$else])]); $statement = new T\If_($statement->cond, ['stmts'=>$statement->stmts,'else'=>$else]); }
                $narrow = $this->narrowed($statement->cond, $scope);
                $inner = $narrow && $narrow[2] ? $narrow[1] : $scope; $other = $narrow && !$narrow[2] ? $narrow[1] : $scope;
                $then = $inside($statement->stmts, $inner);
                $else = $statement->else ? $inside($statement->else->stmts, $other) : '';
                if ($narrow) $rust .= "match {$narrow[0]} { Some(".(isset($changed[$narrow[4]]) ? 'mut ' : '')."{$narrow[3]}) => { ".($narrow[2] ? $then : $else).'} None => { '.($narrow[2] ? $else : $then).'} } ';
                else $rust .= 'if '.$this->condition_($statement->cond, $scope)." { $then}".($else==='' ? '' : " else { $else}").' ';
                // if ($x === null) return $query; leaves an $x that is there.
                if ($narrow && !$narrow[2] && !$statement->else && str_ends_with($then, $this->leaves) && $statement->cond instanceof E\BinaryOp && $statement->cond->left instanceof E\Variable) {
                    $local = $this->local($statement->cond->left->name, $scope);
                    $rust = substr($rust, 0, strrpos($rust, 'match ')).'let Some('.(isset($changed[$statement->cond->left->name]) ? 'mut ' : '')."$local) = {$narrow[0]} else { $then}; ";
                    $kind = $narrow[1][$statement->cond->left->name][0];
                    $scope[$statement->cond->left->name] = [$kind,in_array($kind, ['int','bool','uuid','float'], true) ? $local : "$local.clone()",false,isset($this->outer[$statement->cond->left->name]) ? [null] : []];
                }
                continue;
            }
            if ($statement instanceof T\Return_) {
                if ($statement->expr && !($statement->expr instanceof E\Variable && $statement->expr->name===$query)) $rust .= $this->step($m, $statement->expr, $query, $scope);
                return $rust.$this->leaves;
            }
            if (!$statement instanceof T\Expression) throw new NoRust('a '.basename(str_replace('\\', '/', $statement::class)));
            $x = $statement->expr;
            if ($x instanceof E\FuncCall && $x->name instanceof Node\Name && class_basename((string)$x->name)==='assert') continue;
            if ($x instanceof E\Assign && $x->var instanceof E\Variable && $x->var->name===$query) $x = $x->expr;
            if ($x instanceof E\Assign && $x->var instanceof E\Variable) { $rust .= $this->statement($x, $scope, $changed, 'the scope'); continue; }
            $rust .= $this->step($m, $x, $query, $scope);
        }
        return $rust;
    }

    // One chain on the query.
    private function step(array $m, E $x, string $query, array $scope): string
    {
        $calls = [];
        for (;$x instanceof E\MethodCall;$x=$x->var) array_unshift($calls, $x);
        if (!$x instanceof E\Variable || $x->name!==$query) throw new NoRust('it is not a chain on the query');
        $rust = ''; $group = null;
        $flush = function () use (&$group, &$rust, $m, $scope): void {
            if ($group===null) return;
            $asks = $this->asking($m, $group, $scope);
            if ($this->led) throw new NoRust('it begins with an or');
            $this->where_($this->ored);
            $rust .= 'query = query.filter('.implode(' & ', $asks).'); ';
            $group = null;
        };
        foreach ($calls as $call) {
            $name = $call->name instanceof Node\Identifier ? (string)$call->name : throw new NoRust('a dynamic method');
            $args = array_map(static fn($arg)=>$arg instanceof Node\Arg && !$arg->unpack ? $arg->value : throw new NoRust('an unpacked argument'), $call->args);
            if (in_array($name, ['withoutGlobalScope','withoutGlobalScopes','withTrashed','with','withCount','newQuery'], true)) {
                if (in_array($name, ['with','withCount'], true)) throw new NoRust("it calls $name()");
                if ($name==='withTrashed' && !$this->trashing($name, $call->args, false)) throw new NoRust('it calls withTrashed(false)');
                continue;
            }
            if (preg_match('/^(or)?where/i', $name) && !in_array($name, ['whereHas','whereDoesntHave'], true) || $name==='onlyTrashed') { $group = new E\MethodCall($group ?? new E\Variable('query'), $call->name, $call->args); continue; }
            $flush();
            if (($by=$this->ordering($m, $name, $call->args))!==null) { $rust .= "query = query$by; "; continue; }
            switch ($name) {
                case 'limit': case 'take':
                    [$type, $value] = $this->typed($args[0], $scope);
                    // One below zero is none: what there was stays.
                    $rust .= match (true) {
                        $type==='const' && is_int($value)=>$value<0 ? '' : "query = query.limit($value); ",
                        $type==='int'=>"query = match u64::try_from($value) { Ok(many) => query.limit(many), Err(_) => query }; ",
                        default=>throw new NoRust('a limit'),
                    };
                    break;
                case 'when': case 'unless':
                    $does = $args[1] ?? throw new NoRust("it calls $name()");
                    if (isset($args[2]) || !$does instanceof E\Closure && !$does instanceof E\ArrowFunction) throw new NoRust("it calls $name()");
                    $inner = $scope; $body = $does instanceof E\ArrowFunction ? [new T\Expression($does->expr)] : $does->stmts;
                    $test = $args[0]; $value = $does->params[1]->var->name ?? null;
                    if ($value!==null) $inner[$value] = $this->typed($test, $scope);
                    if ($test instanceof E\Variable && ($type=$scope[$test->name][0] ?? '') && $type[0]==='?') {
                        // Inside, the value is there.
                        $one = self::fresh($scope); $there = [$type==='?place' ? 'int' : substr($type, 1),in_array($type, ['?int','?place','?bool','?uuid','?float'], true) ? $one : "$one.clone()",false,[null]];
                        $inner[$test->name] = $there; if ($value!==null) $inner[$value] = $there;
                        if ($name==='unless') throw new NoRust('it calls unless()');
                        if (in_array($type, ['?json','?decimal'], true)) throw new NoRust('whether a '.substr($type, 1).' is empty');
                        $empty = ['?str'=>"!$one.is_empty() && $one != \"0\"",'?int'=>"$one != 0",'?place'=>"$one != 0",'?bool'=>$one,'?float'=>"$one != 0.0"][$type] ?? 'true';
                        $rust .= "if let Some($one) = {$scope[$test->name][1]} && ($empty) { ".$this->part(fn()=>$this->its($m, $this->named_($body, $does->params[0]->var->name ?? $query, $query), $query, $inner, $does)).'} ';
                        break;
                    }
                    $condition = $this->truth($test, $scope) ?? $this->condition_($test, $scope);
                    $rust .= 'if '.($name==='unless' ? "!($condition)" : $condition).' { '.$this->part(fn()=>$this->its($m, $this->named_($body, $does->params[0]->var->name ?? $query, $query), $query, $inner, $does)).'} ';
                    break;
                case 'whereHas': case 'whereDoesntHave': case 'has': case 'doesntHave':
                    if (isset($args[2]) || in_array($name, ['has','doesntHave'], true) && isset($args[1])) throw new NoRust("it counts what $name() finds");
                    $this->where_();
                    $rust .= 'query = query.filter('.$this->having($m, (string)$this->constant($args[0]), $args[1] ?? null, in_array($name, ['whereHas','has'], true), $scope).'); ';
                    break;
                default:
                    // Another scope of the model.
                    $rust .= $this->another($m, $name, $args, $scope) ?? throw new NoRust("it calls $name()");
            }
        }
        $flush();
        return $rust;
    }

    // An orderBy(), orderByDesc(), latest() or oldest(), or null for another call.
    private function ordering(array $m, string $name, array $args): ?string
    {
        if (!in_array($name, ['orderBy','orderByDesc','latest','oldest'], true)) return null;
        foreach ($args as $arg) if (!$arg instanceof Node\Arg || $arg->unpack || $arg->name) throw new NoRust('an unpacked or named argument');
        $column = isset($args[0]) ? $this->constant($args[0]->value) : null;
        if ($name==='latest' || $name==='oldest') $column ??= $m['model']->getCreatedAtColumn() ?? 'created_at';
        $field = $m['fields'][is_string($column) ? self::bare($m, $column) : ''] ?? throw new NoRust('it orders by another table or an expression');
        $way = $name==='orderBy' && isset($args[1]) ? $this->constant($args[1]->value) : ($name==='orderByDesc' || $name==='latest' ? 'desc' : 'asc');
        $way = $way instanceof SortDirection ? ['Ascending'=>'asc','Descending'=>'desc'][$way->name] : (is_string($way) ? strtolower($way) : '');
        if (!in_array($way, ['asc','desc'], true)) throw new NoRust('it orders in a direction that is not constant');
        return ".order_by({$m['name']}::".self::ident($field['field']).".$way())";
    }

    // The statements of a closure whose query has another name.
    private function named_(array $statements, string $from, string $to): array
    {
        if ($from===$to) return $statements;
        return (new PhpParser\NodeTraverser(new PhpParser\NodeVisitor\CloningVisitor, new class($from, $to) extends PhpParser\NodeVisitorAbstract {
            public function __construct(private string $from, private string $to) {}
            public function leaveNode(Node $node) { if ($node instanceof E\Variable && $node->name===$this->from) $node->name = $this->to; return null; }
        }))->traverse($statements);
    }

    // Wheres one after another, whose values may be parameters.
    private function asking(array $m, E $chain, array $scope): array
    {
        $bound = $this->bound; $this->bound = $scope; $types = [];
        try { return $this->conditions($m, $chain, 'query', $types); } finally { $this->bound = $bound; }
    }

    // whereHas('lines', fn ($query) => ...): the rows whose key is among those of the other table.
    private function having(array $m, string $name, ?E $closure, bool $there, array $scope): string
    {
        $relation = $this->built($m['class'])[$name] ?? null;
        if (!$relation instanceof R\HasOneOrMany && !$relation instanceof R\BelongsTo || $relation instanceof R\MorphTo) throw new NoRust("whereHas() of $name");
        $related = $this->models[$relation->getRelated()::class] ?? throw new NoRust('its model is not generated');
        if (!self::together($m, $related)) throw new NoRust('it asks a table of another connection');
        [$own, $other] = $relation instanceof R\BelongsTo ? [$relation->getForeignKeyName(),$relation->getOwnerKeyName()] : [$relation->getLocalKeyName(),$relation->getForeignKeyName()];
        if (!is_string($own) || !is_string($other)) throw new NoRust('its key is several columns');
        [$own, $other] = [$m['fields'][$own] ?? throw new NoRust("no column $own"),$related['fields'][$other] ?? throw new NoRust("no column $other")];
        $filters = [];
        if ($relation instanceof R\MorphOneOrMany) $filters[] = $this->condition($related, 'Basic', $relation->getMorphType(), '=', $relation->getMorphClass());
        $trashed = $closure && (new NodeFinder)->findFirst([$closure], static fn(Node $node)=>$node instanceof E\MethodCall && $node->name instanceof Node\Identifier && (string)$node->name==='onlyTrashed');
        if ($related['soft'] && !$trashed && !in_array(Illuminate\Database\Eloquent\SoftDeletingScope::class, $relation->getQuery()->removedScopes(), true)) $filters[] = $related['name'].'::'.self::ident($related['fields'][$related['soft']]['field']).'.is_null()';
        foreach ($relation->getQuery()->getQuery()->wheres as $where) $filters[] = $this->whereOf($related, $where);
        if ($closure) {
            if (!$closure instanceof E\Closure && !$closure instanceof E\ArrowFunction) throw new NoRust('whereHas() without a closure');
            $body = $closure instanceof E\ArrowFunction ? $closure->expr : (count($closure->stmts)===1 && ($closure->stmts[0] instanceof T\Expression || $closure->stmts[0] instanceof T\Return_) ? $closure->stmts[0]->expr : throw new NoRust('a closure of several statements'));
            [$chain] = $this->named_([new T\Expression($body)], $closure->params[0]->var->name, 'query');
            array_push($filters, ...$this->asking($related, $chain->expr, $scope));
            if ($this->led) throw new NoRust('it begins with an or');
        }
        if ($other['nullable']) $filters[] = $related['name'].'::'.self::ident($other['field']).'.is_not_null()';
        $column = $m['name'].'::'.self::ident($own['field']);
        $in = 'laravel::db::table('.quote($related['place']).').select(['.quote($other['column']).'])'.($filters ? '.filter('.implode(' & ', $filters).')' : '');
        // A row without that key has none of them.
        return $there ? "$column.is_in($in)" : ($own['nullable'] ? "($column.is_not_in($in) | $column.is_null())" : "$column.is_not_in($in)");
    }

    // The query of a relation by its keys, without what it orders: [Rust].
    private function plainly(array $m, array $related, R\Relation $relation, ?string $soft): array
    {
        if (!$relation instanceof R\BelongsTo && !$relation instanceof R\HasOneOrMany) throw new NoRust('it goes through another table');
        [$own, $other] = $relation instanceof R\BelongsTo ? [$relation->getForeignKeyName(),$relation->getOwnerKeyName()] : [$relation->getLocalKeyName(),$relation->getForeignKeyName()];
        [$own, $other] = [$m['fields'][$own],$related['fields'][$other]];
        $filters = [$related['name'].'::'.self::ident($other['field']).($own['nullable'] && !$other['nullable'] ? '.is_in(' : '.eq(').'self.'.self::ident($own['field']).($own['type']==='String' ? '.clone()' : '').')'];
        if ($relation instanceof R\MorphOneOrMany) $filters[] = $this->condition($related, 'Basic', $relation->getMorphType(), '=', $relation->getMorphClass());
        if ($soft) $filters[] = $related['name'].'::'.self::ident($related['fields'][$soft]['field']).'.is_null()';
        foreach ($relation->getQuery()->getQuery()->wheres as $where) $filters[] = $this->whereOf($related, $where);
        return [$this->asks($m, $related).'.filter('.implode(' & ', $filters).')'];
    }

    // The rows of the table between two models, with the columns that PHP gives as `pivot`.
    private function withPivot(array $m, string $name, string $field, R\BelongsToMany $relation): string
    {
        $columns = [$relation->getForeignPivotKeyName(),$relation->getRelatedPivotKeyName(),...$relation->getPivotColumns()];
        $this->skip($m['class'], 'difference', $name, 'without its pivot columns: '.implode(', ', $relation->getPivotColumns()).", which {$field}_pivot() gives");
        $own = $m['fields'][$relation->getParentKeyName()] ?? throw new NoRust('no column '.$relation->getParentKeyName());
        $related = $this->models[$relation->getRelated()::class] ?? throw new NoRust('its model is not generated');
        $filters = ['laravel::db::col('.quote($relation->getForeignPivotKeyName()).').eq(self.'.self::ident($own['field']).'.clone())'];
        if ($relation instanceof R\MorphToMany) $filters[] = 'laravel::db::col('.quote($relation->getMorphType()).').eq('.(in_array($this->typeOf($m, $relation->getTable(), $relation->getMorphType()), ['i16','i32','i64'], true) ? (int)$relation->getMorphClass().'i64' : quote((string)$relation->getMorphClass())).')';
        return "\n    /// The rows of `{$relation->getTable()}` of this one: what PHP gives as `pivot` of each of its `$name`.\n    pub fn {$field}_pivot(&self) -> Builder {\n        ".$this->beside($m, $related, 'self', 'laravel::db::table('.quote($this->place($related['on']!==null ? $related : $m, $relation->getTable())).')').'.select(['.implode(', ', array_map(quote(...), array_values(array_unique($columns)))).'])'
            .'.filter('.implode(' & ', $filters).")\n    }\n";
    }

    // Another scope of the model, on the same query.
    private function another(array $m, string $name, array $args, array $scope): ?string
    {
        $method = $this->methods($m['class'])['scope'.ucfirst($name)] ?? null;
        if (!$method || $this->depth>3) return null;
        $params = $method->params; $query = array_shift($params)?->var->name ?? 'query';
        self::kept($params, $method->stmts ?? []);
        $inner = [];
        foreach ($params as $at=>$param) $inner[$param->var->name] = $this->typed($args[$at] ?? $param->default ?? throw new NoRust("$name() without an argument"), $scope);
        ++$this->depth;
        // PHP puts between parentheses what a scope adds: its wheres are apart, and one more for this one.
        $this->wheres[] = [0,false];
        try { $rust = $this->part(fn()=>$this->its($m, $method->stmts ?? [], $query, $inner)); } finally { --$this->depth; [$many] = array_pop($this->wheres); }
        if ($many) $this->where_();
        return $rust;
    }
}
