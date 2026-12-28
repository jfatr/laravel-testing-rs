<?php
// What the application does around a write once the row is there, and around a delete: observers and closures of
// created, updated, saved, deleted, trashed, restored and forceDeleted, as Rust that runs where PHP runs them.
use Illuminate\Database\Eloquent\Relations as R;
use PhpParser\Node;
use PhpParser\Node\Expr as E;
use PhpParser\Node\Scalar as S;
use PhpParser\Node\Stmt as T;

trait Events
{
    // The moments at which each event happens. A soft delete and a real one are different moments.
    private const array MOMENTS = ['created'=>['created'],'updated'=>['updated'],'saved'=>['created','updated'],'deleting'=>['trashing','deleting'],'forceDeleting'=>['deleting'],
        'trashed'=>['trashed'],'deleted'=>['trashed','deleted'],'forceDeleted'=>['deleted'],'restoring'=>['restoring'],'restored'=>['restored']];

    private ?string $moment = null;  // which of them the Rust being written is for
    private array $pending = [];     // variable => column => value, for the columns set and not saved yet

    // The Rust of a listener for each moment of its event, whole or not at all.
    private function after(array $m, Closure|string $listener, string $event): array
    {
        if (is_string($listener)) {
            [$class, $name] = [...explode('@', $listener),$event];
            // It keeps a search index, which no row shows.
            if ($class==='Laravel\\Scout\\ModelObserver') { $this->skip($m['class'], 'difference', $event, 'Laravel Scout keeps its search index in PHP, and here nothing does'); return []; }
            if (!class_exists($class) || !$this->mine($class)) throw new NoRust("an observer of a package: $class");
            $method = $this->methods($class)[$name] ?? throw new NoRust("an observer: $listener");
            if ((new ReflectionClass($class))->implementsInterface(Illuminate\Contracts\Queue\ShouldQueue::class)) throw new NoRust("$listener is queued");
            if ((new ReflectionClass($class))->implementsInterface(Illuminate\Contracts\Events\ShouldHandleEventsAfterCommit::class) || ((new ReflectionClass($class))->getDefaultProperties()['afterCommit'] ?? false)) $this->skip($m['class'], 'difference', $event, "$class waits for the transaction to end, and here it runs at once");
            [$self, $statements, $row] = [$class, $method->stmts ?? [], $method->params[0]->var->name ?? 'row'];
        } else {
            $closure = $this->closure(new ReflectionFunction($listener));
            [$self, $statements, $row] = [$m['class'], $closure instanceof E\ArrowFunction ? [new T\Expression($closure->expr)] : $closure->stmts, $closure->params[0]->var->name];
        }
        $made = [];
        $kept = [$this->moment, $this->pending, $this->self];
        try {
            foreach (self::MOMENTS[$event] as $moment) {
                if (in_array($moment, ['trashing','trashed','restoring','restored'], true) && !$m['soft']) continue;
                [$this->moment, $this->pending, $this->self, $this->alone, $this->unlocked, $this->absent, $this->logs] = [$moment, [], $self, false, false, [], false]; $this->cached = false;
                $made[$moment] = $this->deeds($statements, [$row=>['model:'.$m['class'],'row']]);
                if ($this->pending) throw new NoRust('it sets columns that it does not save');
                if ($this->wanted) throw new NoRust('it creates rows with a factory');
                $this->differs($m['class'], $event, is_string($listener) ? $listener : 'a closure');
            }
        } finally {
            [$this->moment, $this->pending, $this->self] = $kept;
        }
        return $made;
    }

    // The functions of a model for the moments at which something happens, its listeners and its soft deletes.
    private function moments(array $m, array $acts): string
    {
        $name = $m['name']; $rust = $listen = '';
        $body = static fn(string $moment)=>trim($acts[$moment] ?? '');
        $titles = ['created'=>'once a row is there: `created` and `saved`','updated'=>'once a row has changed: `updated` and `saved`','trashing'=>'before a soft delete','trashed'=>'after a soft delete',
            'deleting'=>'before the row goes','deleted'=>'once the row is gone','restoring'=>'before the row comes back','restored'=>'once the row is back'];
        foreach ($titles as $moment=>$title) if ($body($moment)!=='') {
            $changes = $moment==='updated' ? ", changes: &Changes<Self>" : '';
            $rust .= "\n    /// What PHP does $title.\n    async fn on_$moment(mut row: Self$changes) -> laravel::Result<()> {\n        {$acts[$moment]}\n        Ok(())\n    }\n";
        }
        if (app('events')->hasListeners("eloquent.saved: {$m['class']}") && $body('updated')!=='') $this->skip($m['class'], 'difference', 'saved', 'increment() and decrement() say `updated` alone in PHP, and here what `saved` does too; a save() that changes nothing says `saved` in PHP, and nothing here');
        $snake = Illuminate\Support\Str::snake($name);
        foreach (['created'=>'Created','updated'=>'Updated','deleted'=>'Deleted'] as $moment=>$event) if ($body($moment)!=='')
            $listen .= "\n#[laravel::event::listener(at_dispatch)]\npub async fn {$snake}_$moment(event: laravel::event::Event<laravel::model::$event<$name>>) -> laravel::Result<()> {\n    $name::on_$moment(event.model.clone()".($moment==='updated' ? ', &event.changes' : '').").await\n}\n";
        if ($m['soft'] && $m['whole']!==[]) {
            $deleted = $m['fields'][$m['soft']];
            if ($deleted['type']==='Timestamp' && $deleted['nullable']) {
                $own = self::ident($deleted['field']); $key = self::ident($m['fields'][$m['key']]['field']);
                $one = $m['whole'] ? 'self.this_row()' : "Self::query().filter(Self::$key.eq(self.$key".($m['fields'][$m['key']]['type']==='String' ? '.clone()' : '').'))';
                $now = $deleted['zone'] ? 'laravel::now().timestamp()' : 'crate::dates::now_as_stored()';
                $stamp = $m['model']->usesTimestamps() ? $m['fields'][$m['model']->getUpdatedAtColumn()] ?? null : null;
                $set = $also = '';
                if ($stamp && $stamp['type']==='Timestamp') { $at = self::ident($stamp['field']); $set = ".$at(now)"; $also = "            self.$at = ".($stamp['nullable'] ? 'Some(now)' : 'now').";\n"; }
                $call = static fn(string $moment)=>$body($moment)==='' ? '' : "            Self::on_$moment(self.clone()).await?;\n";
                $later = "std::pin::Pin<Box<dyn Future<Output = laravel::Result<()>> + Send + '_>>";
                // A model may have a column or a method of these names.
                $free = fn(string $one)=>!isset($m['fields'][$one]) && !in_array($one, array_column($m['relations'], 'field'), true) ? $one : $one.'_row';
                $rust .= "\n    /// `delete()` of a model with `SoftDeletes`, and its events. laravel-rust's own `delete` is `forceDelete()`.\n    pub fn {$free('trash')}(&mut self) -> $later {\n        Box::pin(async move {\n".$call('trashing')."            let now = $now;\n            $one.update().$own(now)$set.await?;\n            self.$own = Some(now);\n$also".$call('trashed')."            Ok(())\n        })\n    }\n";
                $rust .= "\n    /// `restore()`, and its events.\n    pub fn {$free('restore')}(&mut self) -> $later {\n        Box::pin(async move {\n".$call('restoring').($m['whole'] ? "            $one.update().$own(None::<Timestamp>).await?;\n            self.$own = None;\n" : "            self.update().$own(None::<Timestamp>).await?;\n").$call('restored')."            Ok(())\n        })\n    }\n";
                $this->done('soft deletes');
            }
        }
        return $rust==='' ? '' : "impl $name {\n".substr($rust, 1)."}\n$listen";
    }

    // --- What only these bodies do ------------------------------------------

    // The model that a variable or an expression holds, as [class, a place in Rust that can change, what comes before].
    private function holds(E $x, array &$scope): ?array
    {
        if ($x instanceof E\Variable && is_string($x->name)) {
            $type = $scope[$x->name][0] ?? null;
            return is_string($type) && str_starts_with($type, 'model:') ? [substr($type, 6),preg_replace('/\.clone\(\)$/', '', $scope[$x->name][1]),''] : null;
        }
        if (!$x instanceof E\PropertyFetch && !$x instanceof E\NullsafePropertyFetch && !$x instanceof E\MethodCall && !$x instanceof E\StaticCall) return null;
        try { [$type, $value] = $this->typed($x, $scope); } catch (NoRust) { return null; }
        if (!is_string($value) || !str_starts_with(ltrim((string)$type, '?'), 'model:')) return null;
        $local = 'held_'.(++$this->labels);
        $class = substr(ltrim($type, '?'), 6);
        return [$class,$local,"let mut $local = $value".($type[0]==='?' ? '.ok_or_else(|| laravel::Error::msg('.quote('a call on null')."))?" : '').'; '];
    }

    // Whether a write without events would leave out what the application does in a hook.
    private function quietlyWrites(string $class): string
    {
        foreach (['saving','creating','updating'] as $event) foreach (app('events')->getRawListeners()["eloquent.$event: $class"] ?? [] as $_) throw new NoRust("it writes a {$this->models[$class]['name']} without its events, and laravel-rust runs $event all the same");
        return '.quietly()';
    }

    // A column that is set, and saved after it.
    private function pend(array $m, array $field, string $row, string $value, bool $missing): string
    {
        $name = $field['column'];
        if (isset($m['setters'][$name])) throw new NoRust("it sets $name, which has a mutator");
        if ($missing && !$field['nullable']) return '';
        $own = $this->pending[$row][$name] ?? "$row.".self::ident($field['field']);
        $local = preg_replace('/\W+/', '_', $name).'_'.(++$this->labels);
        $this->pending[$row][$name] = $local;
        return "let $local: ".($field['nullable'] ? "Option<{$field['type']}>" : $field['type']).' = '.($missing ? "if $own.is_some() { $own.clone() } else { $value }" : $value).'; ';
    }

    // A statement of these bodies, or null for the ones that others know.
    private function does(E $x, array &$scope): ?string
    {
        if ($x instanceof E\ConstFetch) return '';
        // $row->parent?->update(...)
        if ($x instanceof E\NullsafeMethodCall) {
            [$type, $value] = $this->typed($x->var, $scope);
            if ($type==='const' && $value===null) return '';
            if (!str_starts_with($type, '?model:')) return str_starts_with($type, 'model:') ? $this->act(new E\MethodCall($x->var, $x->name, $x->args), $scope, []) : null;
            $local = 'found_'.(++$this->labels); $inner = [$local=>[substr($type, 1),$local]]+$scope;
            return "if let Some(mut $local) = $value { ".$this->act(new E\MethodCall(new E\Variable($local), $x->name, $x->args), $inner, []).'} ';
        }
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && $x->var->name instanceof Node\Identifier && $x->var->var instanceof E\Variable && ($on=$this->holds($x->var->var, $scope))) {
            $m = $this->models[$on[0]]; $name = (string)$x->var->name;
            $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
            if (isset($m['setters'][$name])) throw new NoRust("it sets $name, which has a mutator");
            $given = $this->cast($m, $name, $x->expr, $scope) ?? $this->typed($x->expr, $scope);
            return $this->pend($m, $field, $on[1], $this->exact($field, ...$given), false);
        }
        if ($x instanceof E\Assign || !$x instanceof E\MethodCall || !$x->name instanceof Node\Identifier) return null;
        $name = (string)$x->name;
        if ($name==='each' || $x->var instanceof E\PropertyFetch && (string)($x->var->name instanceof Node\Identifier ? $x->var->name : '')==='each') {
            // ->each(fn ($child) => $child->delete()) and ->each->delete()
            if ($name==='each') {
                [$list, $does] = [$x->var, $x->args[0]->value];
                if (!$does instanceof E\Closure && !$does instanceof E\ArrowFunction || count($does->params)!==1) throw new NoRust('each() without a closure of one parameter');
                return $this->loop($list, $does->params[0]->var->name, $does instanceof E\ArrowFunction ? [new T\Expression($does->expr)] : $does->stmts, $scope);
            }
            return $this->loop($x->var->var, 'one', [new T\Expression(new E\MethodCall(new E\Variable('one'), $x->name, $x->args))], $scope);
        }
        if (in_array($name, ['load','loadMissing','loadCount','unsetRelation','setRelation'], true) && $this->holds($x->var, $scope)) return '';
        if (in_array($name, ['attach','detach'], true)) return $this->pivot($x, $scope);
        // A method of a model that is no variable: $line->order->count().
        if (!$x->var instanceof E\Variable && ($on=$this->holds($x->var, $scope)) && method_exists($on[0], $name) && $this->own((string)(new ReflectionMethod($on[0], $name))->getFileName()) && !(($type=(new ReflectionMethod($on[0], $name))->getReturnType()) instanceof ReflectionNamedType && is_a($type->getName(), R\Relation::class, true))) {
            $inner = [$on[1]=>["model:$on[0]",$on[1]]]+$scope;
            return '{ '.$on[2].$this->act(new E\MethodCall(new E\Variable($on[1]), $x->name, $x->args), $inner, []).'} ';
        }
        if (!in_array($name, ['update','updateQuietly','save','saveQuietly','increment','decrement','incrementQuietly','decrementQuietly','delete','deleteQuietly','forceDelete','restore','touch','refresh','forceFill','fill'], true)) return null;
        if (!($on=$this->holds($x->var, $scope))) return null;
        [$class, $rust, $before] = $on;
        $m = $this->models[$class]; $quiet = str_ends_with($name, 'Quietly');
        if ($m['whole']!==null) throw new NoRust("it changes a {$m['name']}, which has no single key");
        $var = $rust;
        $later = $quiet ? $this->quietlyWrites($class) : '';
        switch ($name) {
            case 'update': case 'updateQuietly': case 'save': case 'saveQuietly':
                $set = '';
                foreach ($this->pending[$var] ?? [] as $column=>$local) $set .= '.'.self::ident($m['fields'][$column]['field'])."($local)";
                unset($this->pending[$var]);
                if (str_starts_with($name, 'update')) $set .= $this->given($class, $x->args[0]->value ?? throw new NoRust('update() of nothing'), $scope)[0];
                // Laravel writes nothing when nothing changed, and laravel-rust neither.
                // What it gives may come from the row itself, which is changing.
                if (str_contains($set, "$rust.")) { $own = 'old_'.(++$this->labels); $before .= "let $own = $rust.clone(); "; $set = preg_replace('/(?<![\w.])'.preg_quote($rust, '/').'\./', "$own.", $set); }
                return $set==='' ? $before : "$before$rust.update()$set$later.await?; ";
            case 'increment': case 'decrement': case 'incrementQuietly': case 'decrementQuietly':
                if (count($x->args)>2) throw new NoRust("it calls $name()");
                if (app('events')->hasListeners("eloquent.saved: $class")) throw new NoRust("$name() of a {$m['name']} says `updated` and not `saved`, and here it says both");
                $field = $m['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
                $by = isset($x->args[1]) ? $this->fit(['nullable'=>false]+$field, ...$this->typed($x->args[1]->value, $scope)) : '1';
                return "$before$rust.".(str_starts_with($name, 'inc') ? 'increment' : 'decrement')."({$m['name']}::".self::ident($field['field']).", $by)$later.await?; ";
            case 'delete': case 'deleteQuietly':
                if ($quiet && $m['soft']) throw new NoRust('it deletes without events');
                return $before.$rust.($quiet ? '.delete_quietly()' : ($m['soft'] ? '.trash()' : '.delete()')).'.await?; ';
            case 'forceDelete': return "$before$rust.delete().await?; ";
            case 'restore': return $m['soft'] ? "$before$rust.restore().await?; " : throw new NoRust('it calls restore()');
            case 'touch': $at = $m['fields'][$m['model']->getUpdatedAtColumn()] ?? throw new NoRust('it calls touch()'); return "$before$rust.update().".self::ident($at['field']).'('.($at['zone'] ? 'laravel::now().timestamp()' : 'crate::dates::now_as_stored()').').await?; ';
            case 'refresh': return "$before$rust.refresh().await?; ";
        }
        throw new NoRust("it calls $name()");
    }

    // The soft delete of the rows of a query, which runs no events in PHP either.
    private function trashes(array $m, string $query): string
    {
        $now = static fn(array $field)=>$field['zone'] ? 'laravel::now().timestamp()' : 'crate::dates::now_as_stored()';
        $deleted = $m['fields'][$m['soft']]; $stamp = $m['model']->usesTimestamps() ? $m['fields'][$m['model']->getUpdatedAtColumn()] ?? null : null;
        return "$query.update().".self::ident($deleted['field']).'('.$now($deleted).')'.($stamp ? '.'.self::ident($stamp['field']).'('.$now($stamp).')' : '').'.await?';
    }

    // Writes a branch, which has to save the columns that it sets.
    private function branch(array $statements, array &$scope): string
    {
        $before = $this->pending;
        $rust = $this->acts($statements, $scope);
        if ($this->pending!==$before) throw new NoRust('it sets columns in a branch and saves them after it');
        return $rust;
    }

    // A loop over rows of the database.
    private function loop(E $list, string $variable, array $statements, array $scope): string
    {
        [$class, $rows] = $this->many($list, $scope) ?? throw new NoRust('a loop over a list that is not constant');
        $local = self::ident(Illuminate\Support\Str::snake($variable));
        $inner = [$variable=>["model:$class",$local]]+$scope;
        $body = $this->turn(fn()=>$this->acts($statements, $inner));
        if (isset($this->pending[$local])) throw new NoRust('it sets columns that it does not save');
        return "for mut $local in $rows { $body} ";
    }

    // The rows of a relation or of a query: [class, Rust].
    private function many(E $x, array $scope): ?array
    {
        if ($x instanceof E\PropertyFetch && $x->name instanceof Node\Identifier && ($on=$this->holds($x->var, $scope)) && $on[2]==='' && ($relation=$this->built($on[0])[(string)$x->name] ?? null) instanceof R\Relation && !$relation instanceof R\BelongsTo && !$relation instanceof R\HasOne) $x = new E\MethodCall($x->var, $x->name);
        elseif ($x instanceof E\MethodCall && in_array((string)($x->name instanceof Node\Identifier ? $x->name : ''), ['get','cursor','lazy'], true) && !$x->args) $x = $x->var;
        $found = $this->asked(new E\MethodCall($x, 'get'), $scope);
        return $found && str_starts_with($found[0], 'list:model:') ? [substr($found[0], 11),$found[1]] : null;
    }

    // ->attach(), ->detach() on a relation of many to many: rows of its table.
    private function pivot(E\MethodCall $x, array &$scope): ?string
    {
        if (!$x->var instanceof E\MethodCall || $x->var->args || !$x->var->name instanceof Node\Identifier || !($on=$this->holds($x->var->var, $scope))) return null;
        [$class, $rust, $before] = $on; $m = $this->models[$class];
        $relation = $this->built($class)[(string)$x->var->name] ?? null;
        if (!$relation instanceof R\BelongsToMany) return null;
        $related = $this->models[$relation->getRelated()::class] ?? throw new NoRust('its model is not generated');
        if ($relation->getPivotClass()!==R\Pivot::class && $relation->getPivotClass()!==R\MorphPivot::class) throw new NoRust('its pivot is a model');
        if ((new ReflectionProperty(R\BelongsToMany::class, 'pivotWheres'))->getValue($relation) || (new ReflectionProperty(R\BelongsToMany::class, 'pivotWhereIns'))->getValue($relation)) throw new NoRust('it filters its pivot');
        $name = $m['on'] ?? $related['on'];
        $table = ($name!==null ? 'laravel::db::connection('.quote($name).')?.table(' : 'laravel::db::table(').quote($this->place($m, $relation->getTable())).')';
        $own = "$rust.".self::ident($m['fields'][$relation->getParentKeyName()]['field'] ?? throw new NoRust('no such column')).'.clone()';
        $type = $relation instanceof R\MorphToMany ? [$relation->getMorphType(),quote((string)$relation->getMorphClass())] : null;
        $ids = [];
        $given = $x->args[0]->value ?? null;
        foreach ($given instanceof E\Array_ ? $given->items : ($given ? [new Node\ArrayItem($given)] : []) as $item) {
            if ($item->key || $item->unpack) throw new NoRust("it calls {$x->name}() with values");
            [$kind, $id] = ($model=$item->value instanceof E\Variable ? $this->holds($item->value, $scope) : null) ? ['',"{$model[1]}.".self::ident($this->models[$model[0]]['fields'][$relation->getRelatedKeyName()]['field']).'.clone()'] : $this->typed($item->value, $scope);
            if ($kind==='const' && is_array($id)) throw new NoRust("it calls {$x->name}() with a list");
            $ids[] = $kind==='const' ? (is_int($id) ? "{$id}_i64" : quote((string)$id)) : (str_contains($kind, '?') ? throw new NoRust('a key that may be null') : $id);
        }
        $by = static fn(string $column)=>'laravel::db::col('.quote($column).')';
        if ((string)$x->name==='detach') return "$before$table.filter(".$by($relation->getForeignPivotKeyName()).".eq($own)".($type ? ' & '.$by($type[0]).".eq({$type[1]})" : '').($given ? ' & '.$by($relation->getRelatedPivotKeyName()).'.is_in(['.implode(', ', $ids).'])' : '').').delete().await?; ';
        if (isset($x->args[1])) throw new NoRust('it calls attach() with values');
        $stamps = '';
        if ($relation->withTimestamps) foreach ([$relation->createdAt(),$relation->updatedAt()] as $column) $stamps .= '.set('.quote($column).', crate::dates::now_as_stored())';
        $lines = '';
        foreach ($ids as $id) $lines .= "$table.insert(laravel::db::Values::new().set(".quote($relation->getForeignPivotKeyName()).", $own).set(".quote($relation->getRelatedPivotKeyName()).", $id)".($type ? '.set('.quote($type[0]).", {$type[1]})" : '')."$stamps).await?; ";
        return $before.$lines;
    }

    // What these bodies ask of the row: [type, Rust], or null.
    private function known(E $x, array $scope): ?array
    {
        // Tests in PHP run in the console, and so does what creates their data here.
        if ($x instanceof E\MethodCall && $x->name instanceof Node\Identifier && !$x->args && $x->var instanceof E\FuncCall && $x->var->name instanceof Node\Name && class_basename((string)$x->var->name)==='app' && !$x->var->args) {
            if ((string)$x->name==='runningInConsole' || (string)$x->name==='runningUnitTests') return ['const',true];
            if ((string)$x->name==='isProduction' || (string)$x->name==='isLocal') return ['const',false];
        }
        if (!$x instanceof E\MethodCall && !$x instanceof E\PropertyFetch || !$x->name instanceof Node\Identifier || $this->moment===null || !($on=$this->held($x->var, $scope)) || $on[1]!=='row') return null;
        $name = (string)$x->name; $m = $this->models[$on[0]];
        if ($this->moment==='method') return in_array($name, ['wasRecentlyCreated','wasChanged','isDirty','getOriginal','getRawOriginal'], true) ? throw new NoRust("it asks $name, which a row does not know here") : null;
        if ($x instanceof E\PropertyFetch) return match ($name) { 'wasRecentlyCreated'=>$this->moment==='created' ? ['const',true] : throw new NoRust('it asks wasRecentlyCreated of a row that changes, which is true too when the same object was created before'), 'exists'=>['const',!in_array($this->moment, ['deleted'], true)], default=>null };
        if ($name==='isForceDeleting') return ['const',in_array($this->moment, ['deleting','deleted'], true)];
        if (in_array($name, ['wasChanged','isDirty'], true)) {
            if ($this->moment==='created' && $name==='wasChanged') return ['const',false];
            if ($this->moment!=='updated') return in_array($this->moment, ['created'], true) ? throw new NoRust("it asks isDirty() of a new row") : ['const',false];
            if (!$x->args) return ['bool','!changes.is_empty()'];
            $columns = [];
            foreach ($x->args as $arg) array_push($columns, ...(array)$this->constant($arg->value));
            $columns = array_filter($columns, static fn($one)=>isset($m['fields'][$one]));
            return $columns ? ['bool','('.implode(' || ', array_map(static fn($one)=>"changes.has({$m['name']}::".self::ident($m['fields'][$one]['field']).')', $columns)).')'] : ['const',false];
        }
        if (in_array($name, ['getOriginal','getRawOriginal'], true) && count($x->args)===1) {
            $field = $m['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
            $own = self::ident($field['field']);
            if ($this->moment==='created') return ['const',null];
            $type = 'column:'.($field['nullable'] ? '?' : '').$field['type'];
            return $this->moment!=='updated' ? [$type,"row.$own.clone()"] : [$type,"(if changes.has({$m['name']}::$own) { changes.old({$m['name']}::$own).clone() } else { row.$own.clone() })"];
        }
        return null;
    }
}
