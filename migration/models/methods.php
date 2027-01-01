<?php
// The model's own methods, and the attributes that it computes when they are read or written.
use Illuminate\Database\Eloquent\Relations as R;
use Illuminate\Support\Str;
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Stmt as T;
use PhpParser\NodeFinder;

trait Methods
{
    // What Laravel calls by itself: other parts read it from the booted model.
    private const array OWN = ['casts','boot','booted','booting','newFactory','getRouteKeyName','getTable','getKeyName','getKeyType','getIncrementing','getConnectionName','getMorphClass','uniqueIds','usesUniqueIds','newUniqueId','getCasts','getHidden','getFillable'];

    // Whether a method that does not say what it returns makes a relation: return $this->hasMany(...).
    private function relates(string $class, ReflectionMethod $method): bool
    {
        if ($method->getReturnType() || !$method->getFileName() || !$this->own($method->getFileName())) return false;
        $body = $this->methods($class)[$method->name]->stmts ?? [];
        if (count($body)!==1 || !$body[0] instanceof T\Return_) return false;
        for ($x=$body[0]->expr;$x instanceof E\MethodCall;$x=$x->var) if ($x->var instanceof E\Variable && $x->var->name==='this') return $x->name instanceof Node\Identifier && in_array((string)$x->name, ['hasOne','hasMany','belongsTo','belongsToMany','morphTo','morphOne','morphMany','morphToMany','morphedByMany','hasOneThrough','hasManyThrough'], true);
        return false;
    }

    // The parameters of a PHP function in Rust: [scope, parameters, the lines that own them, the defaults in PHP, the plain name of each].
    private function parameters(array $list, array $body = []): array
    {
        self::kept($list, $body);
        $changed = self::changes($body, array_flip(array_map(static fn($param)=>$param->var->name, $list)));
        $scope = $params = $defaults = []; $owned = '';
        foreach ($list as $param) {
            $name = $param->var->name; $rust = self::ident(Str::snake($name));
            $type = $param->type; $null = $type instanceof Node\NullableType;
            if ($null) $type = $type->type;
            // Company|int $company: the key, which is all that a row takes of it.
            if ($type instanceof Node\UnionType && !$param->variadic) {
                $names = array_map(strval(...), $type->types); $model = array_values(array_filter($names, fn($one)=>isset($this->models[$one])))[0] ?? null;
                $key = $model ? $this->models[$model]['fields'][$this->models[$model]['key']]['type'] : null;
                if ($model && count($names)>1 && !array_diff($names, ['int','string',$model]) && in_array($key, ['i64','i32','Uuid','String'], true)) {
                    if ($param->default) throw new NoRust("the type of its parameter $name");
                    $scope[$name] = ["column:$key",$key==='String' ? "$rust.clone()" : $rust];
                    $params[] = "$rust: ".($key==='String' ? 'String' : $key);
                    if (isset($changed[$name])) $owned .= "        let mut $rust = $rust;\n";
                    continue;
                }
            }
            $models = $type instanceof Node\UnionType ? array_map(strval(...), $type->types) : ((string)($type instanceof Node\Name ? $type : '')===Illuminate\Database\Eloquent\Model::class ? ['*'] : []);
            if (!$null && !$param->variadic && $models && !array_filter($models, fn($one)=>$one!=='*' && !isset($this->models[$one]))) {
                $scope[$name] = ['morph',$rust,$models];
                $params[] = "$rust: impl Into<Morphed>";
                $owned .= "        let $rust: Morphed = $rust.into();\n";
                continue;
            }
            if ($param->variadic && $type instanceof Node\Name && isset($this->models[(string)$type])) {
                $scope[$name] = ['list:model:'.$type, $rust];
                $params[] = "$rust: Vec<{$this->models[(string)$type]['name']}>";
                continue;
            }
            if ($param->variadic || !$type instanceof Node\Identifier && !$type instanceof Node\Name) throw new NoRust("the type of its parameter $name");
            if ($param->default) $defaults[] = $rust.' = '.(new PhpParser\PrettyPrinter\Standard)->prettyPrintExpr($param->default);
            $type = (string)$type;
            [$kind, $written] = match (true) {
                $type==='string'=>['str','String'], $type==='int'=>['int','i64'], $type==='bool'=>['bool','bool'], $type==='float'=>['float','f64'], $type==='array'=>['json','Value'],
                enum_exists($type)=>["enum:$type", $this->enum($type)],
                isset($this->models[$type])=>["model:$type", $this->models[$type]['name']],
                is_a($type, DateTimeInterface::class, true)=>['zoned','laravel::time::ZonedDateTime'],
                default=>throw new NoRust("a parameter of type $type"),
            };
            $scope[$name] = [($null ? '?' : '').$kind, in_array($kind, ['str','json','zoned'], true) || $null && str_starts_with($kind, 'model:') ? "$rust.clone()" : $rust];
            $params[] = "$rust: ".(str_starts_with($kind, 'model:') ? ($null ? "Option<&$written>" : "&$written") : ($null ? "Option<$written>" : ($kind==='str' ? 'impl Into<String>' : $written)));
            if ($kind==='str' && !$null) $owned .= "        let $rust = $rust.into();\n        let $rust: String = $rust;\n";
            if (str_starts_with($kind, 'model:')) $owned .= "        let $rust = $rust.".($null ? 'cloned()' : 'clone()').";\n";
            if (isset($changed[$name])) $owned .= "        let mut $rust = $rust;\n";
        }
        return [$scope, $params, $owned, $defaults];
    }

    // The type that a function returns for a value, and the value: [Rust type, Rust].
    private function returned(string $type, mixed $value, bool $text = false): array
    {
        if ($type==='const' && is_array($value)) [$type, $value] = ['json','json!('.self::json($value).')'];
        if ($type==='const' && is_float($value)) [$type, $value] = ['float',var_export($value, true)];
        [$type, [$value]] = str_starts_with($type, 'column:') || in_array(ltrim($type, '?'), ['json','date','zoned','float'], true) ? [$type, [$value]] : $this->same([[$type,$value]]);
        if (str_starts_with($type, 'enum:') && $text) [$type, $value] = ['str',"crate::fake::text(&$value)"];
        if (preg_match('/\bfake\b(?!::)/', $value)) throw new NoRust('a random value');
        $maybe = $type[0]==='?' || str_starts_with($type, 'column:?');
        $kind = str_starts_with($type, 'column:') ? substr($type, $maybe ? 8 : 7) : ltrim($type, '?');
        $kind = ['str'=>'String','int'=>'i64','bool'=>'bool','float'=>'f64','uuid'=>'Uuid','json'=>'Value','date'=>'Date'][$kind] ?? (str_starts_with($kind, 'enum:') ? $this->enum(substr($kind, 5)) : (str_starts_with($type, 'column:') ? $kind : throw new NoRust("a $kind")));
        return [$maybe ? "Option<$kind>" : $kind, $value];
    }

    // Writes a body that is not a hook's, which may not take for granted what a hook does.
    private function apart(Closure $write, string $self, string $name): mixed
    {
        $kept = [$this->label, $this->moment, $this->self, $this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->pending, $this->alone, $this->absent, $this->logs, $this->cached, $this->unlocked, $this->fixed, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended];
        $uses = $this->uses; $this->uses = []; $made = null;
        try {
            [$this->label, $this->moment, $this->self, $this->eager, $this->siblings, $this->bound, $this->needs, $this->pending, $this->alone, $this->absent, $this->logs, $this->unlocked] = [["'none"], 'method', $self, false, null, null, [], [], false, [], false, false]; $this->cached = false; $this->fixed = $this->plain = $this->gone = $this->from = $this->ended = []; $this->unguarded = false;
            $found = $write();
            if ($this->alone) throw new NoRust('it asks who is logged in');
            if ($this->absent) throw new NoRust('it asks the container for '.array_key_first($this->absent));
            if ($this->needs) throw new NoRust('it creates rows with a factory');
            if ($this->pending) throw new NoRust('it sets columns that it does not save');
            $this->differs($self, $name, "$name()");
            return $made = $found;
        } finally {
            [$this->label, $this->moment, $this->self, $this->async, $this->eager, $this->siblings, $this->bound, $this->needs, $this->pending, $this->alone, $this->absent, $this->logs, $this->cached, $this->unlocked, $this->fixed, $this->unguarded, $this->plain, $this->gone, $this->from, $this->ended] = $kept;
            // What a failed attempt wrote is not written.
            $this->uses = $made===null ? $uses : [...$uses,...$this->uses];
        }
    }

    // A method of the model: of the row alone, or asking the database, or changing the row.
    private function method(array &$m, string $name, T\ClassMethod $method): string
    {
        self::kept($method->params, $method->stmts ?? []);
        [$scope, $params, $owned, $defaults] = $this->parameters($method->params);
        $rust = Str::snake($name);
        $taken = [...array_column($m['relations'], 'field'),...array_values($m['functions'] ?? []),'trash','restore','not_deleted','this_row'];
        if (isset($m['fields'][$rust]) || isset($this->generated[$rust]) || in_array($rust, $taken, true)) $rust .= '_method';
        if (in_array($rust, $taken, true)) throw new NoRust("another function is called $rust");
        $static = $method->isStatic();
        $doc = "    /// `$name()` in PHP.\n".($defaults ? '    /// PHP\'s defaults: `'.str_replace("\n", ' ', implode('`, `', $defaults))."`.\n" : '');
        $self = $static ? [] : ['this'=>["model:{$m['class']}",'self']];
        $received = array_values(array_map(static fn($one)=>preg_replace('/\.clone\(\)$/', '', $one[1]), array_filter($scope, static fn($one)=>str_starts_with(ltrim($one[0], '?'), 'model:'))));
        $first = null; $returns = (new NodeFinder)->findFirst($method->stmts ?? [], static fn(Node $node)=>$node instanceof T\Return_ && $node->expr)!==null;
        $text = $method->returnType instanceof Node\Identifier && (string)$method->returnType==='string';
        if ($returns) foreach ([false,true] as $waits) {
            try {
                [$type, $value] = $this->apart(function () use ($method, $scope, $self, $name, $waits, $received): array { $this->async = $waits; $this->fixed = [...$received,'self']; return $this->block($method->stmts, $self+$scope, $name); }, $m['class'], $name);
                [$type, $value] = $this->returned($type, $value, $text);
                $fails = str_contains($value, '.await') || preg_match('/\)\?(?!\s*\{)/', $value)===1;
                if ($fails && !$waits) throw new NoRust('it may fail');
                // Only what never waits is a plain function.
                $list = implode(', ', [...($static ? [] : ['&self']),...$params]);
                $m['functions'][$name] = $rust;
                return $doc.'    pub '.($fails ? 'async ' : '').'fn '.self::ident($rust)."($list) -> ".($fails ? "laravel::Result<$type>" : $type)." {\n$owned        ".($fails ? "Ok($value)" : $value)."\n    }\n";
            } catch (NoRust $e) {
                $first ??= $e->getMessage();
            }
        }
        if ($static) throw new NoRust($first ?? 'it returns nothing');
        // What it does to its row, and what it returns after that.
        $statements = $method->stmts ?? []; $last = end($statements);
        // return $this; is for a chain.
        if ($last instanceof T\Return_ && ($last->expr===null || $last->expr instanceof E\Variable && $last->expr->name==='this')) array_pop($statements);
        elseif ($last instanceof T\Return_ && $last->expr instanceof E\MethodCall && (!$method->returnType || $method->returnType instanceof Node\Identifier && in_array((string)$method->returnType, ['bool','void','int'], true))) $statements[array_key_last($statements)] = new T\Expression($last->expr);
        elseif ($returns) throw new NoRust($first);
        if ((new NodeFinder)->findFirst($statements, static fn(Node $node)=>$node instanceof T\Return_ && $node->expr)) throw new NoRust($first ?? 'it returns in the middle');
        $owned = $this->parameters($method->params, $statements)[2];
        $body = $this->apart(function () use ($statements, $m, $scope, $received): string { $this->fixed = $received; return $this->deeds($statements, ['this'=>["model:{$m['class']}",'row']]+$scope); }, $m['class'], $name);
        if ($this->wanted) throw new NoRust('it creates rows with a factory');
        if (trim($body)==='') throw new NoRust('it does nothing here');
        $m['functions'][$name] = $rust;
        return $doc.'    pub async fn '.self::ident($rust).'('.implode(', ', ['&mut self',...$params]).") -> laravel::Result<()> {\n$owned        let mut row = self.clone();\n        $body\n        *self = row;\n        Ok(())\n    }\n";
    }

    // Whether PHP gives a value to a mutator of the model before the row has it. Its casts don't see that value.
    private function mutates(array $m, string $name): bool
    {
        try { return $m['model']->hasSetMutator($name) || $m['model']->hasAttributeSetMutator($name); } catch (Throwable) { return true; }
    }

    // Whether an expression gives itself back what it gave: made of what does, whichever text comes. Any other is not known.
    private static function calm(E $x, string $value): bool
    {
        if ($x instanceof E\Variable) return $x->name===$value;
        if ($x instanceof E\Cast\String_) return self::calm($x->expr, $value);
        if ($x instanceof E\BinaryOp\Coalesce) return self::calm($x->left, $value) && $x->right instanceof E\ConstFetch;
        if ($x instanceof E\Ternary) return $x->if && $x->cond instanceof E\Variable && $x->cond->name===$value && self::calm($x->if, $value) && $x->else instanceof E\ConstFetch;
        $name = ($x instanceof E\FuncCall || $x instanceof E\StaticCall && $x->class instanceof Node\Name && class_basename((string)$x->class)==='Str') && ($x->name instanceof Node\Name || $x->name instanceof Node\Identifier) ? strtolower(class_basename((string)$x->name)) : '';
        $known = $x instanceof E\FuncCall ? ['trim','ltrim','rtrim','strtolower','strtoupper','mb_strtolower','mb_strtoupper'] : ['lower','upper','trim','ltrim','rtrim','squish','slug'];
        return in_array($name, $known, true) && count($x->args)===1 && $x->args[0] instanceof Node\Arg && self::calm($x->args[0]->value, $value);
    }

    // Whether a mutator leaves as it is what it stored before, as an upper case does. PHP says when it does not, for texts with what it looks for; that it does, only its code.
    private function settles(array $m, string $column): ?bool
    {
        $values = array_filter(self::samples($m['fields'][$column]), static fn($one)=>$one!==null); $studly = Str::studly($column); $methods = $this->methods($m['class']);
        $all = array_filter([$methods["set{$studly}Attribute"] ?? null,$methods[lcfirst($studly)] ?? null]);
        if ($m['fields'][$column]['type']==='String') {
            $values[] = 'a&b<c>d\'e"f\\g%h#i';
            foreach ((new NodeFinder)->findInstanceOf($all, Node\Scalar\String_::class) as $one) array_push($values, $one->value, $one->value.$one->value, "a{$one->value}b");
        }
        $store = static function (mixed $value) use ($m, $column): mixed { $row = $m['model']->newInstance(); $row->$column = $value; return $row->getAttributes()[$column] ?? throw new NoRust('it stores nothing'); };
        try { if (!array_all($values, static function (mixed $value) use ($store): bool { $once = $store($value); return $store($once)===$once; })) return false; } catch (Throwable) { return false; }
        // The setter alone, whatever its getter does: fn ($value) => ..., or one statement that gives the column its value.
        $set = count($all)===1 ? $m['sets'][$column] ?? null : null; $line = $set instanceof T\ClassMethod && count($set->stmts ?? [])===1 && $set->stmts[0] instanceof T\Expression ? $set->stmts[0]->expr : null;
        $gives = $set instanceof E\ArrowFunction ? $set->expr : ($line instanceof E\Assign ? $line->expr : null);
        return $gives && is_string($set->params[0]->var->name ?? null) && self::calm($gives, $set->params[0]->var->name) ? true : null;
    }

    // What a mutator stores: column => Rust, from `value`.
    private function stores(array $m, string $column, E\Closure|E\ArrowFunction|T\ClassMethod $set): array
    {
        $field = $m['fields'][$column] ?? null;
        if (!$set->params) throw new NoRust('its setter receives nothing');
        if (!$field) throw new NoRust("it stores other columns than $column, which is none: laravel-rust has no such attribute to give");
        $scope = [$set->params[0]->var->name=>['column:'.($field['nullable'] ? '?' : '').$field['type'],'value.clone()']];
        if (isset($set->params[1]) && (new NodeFinder)->findFirst($set->stmts ?? [$set->expr], static fn(Node $node)=>$node instanceof E\Variable && $node->name===$set->params[1]->var->name)) throw new NoRust('its setter reads the other attributes');
        $stored = [];
        $put = function (string $to, E $x) use (&$stored, $m, &$scope): void {
            $into = $m['fields'][$to] ?? throw new NoRust("$to is no column");
            $stored[$to] = $this->exact($into, ...$this->typed($x, $scope));
            if (preg_match('/\bfake\b(?!::)/', $stored[$to])) throw new NoRust('a random value');
        };
        $give = function (E $x) use ($put, $column): void {
            if (!$x instanceof E\Array_ || !array_filter($x->items, static fn($item)=>$item?->key)) { $put($column, $x); return; }
            foreach ($x->items as $item) $put((string)$this->constant($item->key), $item->value);
        };
        if ($set instanceof E\ArrowFunction) { $give($set->expr); return $stored; }
        $lines = '';
        foreach ($set->stmts as $at=>$statement) {
            $x = $statement instanceof T\Expression ? $statement->expr : null;
            // $this->attributes['column'] = ...
            if ($x instanceof E\Assign && $x->var instanceof E\ArrayDimFetch && $x->var->var instanceof E\PropertyFetch && (string)$x->var->var->name==='attributes' && $x->var->dim) { $put((string)$this->constant($x->var->dim), $x->expr); continue; }
            if ($set instanceof E\Closure) {
                [$type, $value] = [null,null];
                $rest = array_slice($set->stmts, $at);
                if ($statement instanceof T\Return_ && $statement->expr) { $give($statement->expr); break; }
                $stored[$column] = $this->exact($field, ...$this->block($rest, $scope, 'its setter'));
                break;
            }
            if ($x instanceof E\Assign && $x->var instanceof E\Variable) { $before = $lines; $lines .= $this->statement($x, $scope, [], 'its setter'); if ($lines!==$before) throw new NoRust('its setter is more than an expression'); continue; }
            throw new NoRust('its setter is more than an expression');
        }
        return $stored ?: throw new NoRust('its setter stores nothing');
    }
}
