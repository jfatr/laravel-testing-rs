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
    private ?string $event = null;   // and the event, as PHP names it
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
        // Only a model with SoftDeletes says these.
        if (!$m['soft'] && in_array($event, ['forceDeleting','forceDeleted'], true)) return [];
        $made = [];
        $kept = [$this->moment, $this->pending, $this->self, $this->event]; $this->event = $event;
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
            [$this->moment, $this->pending, $this->self, $this->event] = $kept;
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
        if (self::trashable($m)) {
            {
                $deleted = $m['fields'][$m['soft']];
                $own = self::ident($deleted['field']); $key = self::ident($m['fields'][$m['key']]['field']);
                $one = $m['whole'] ? 'self.this_row()' : self::here().".filter(Self::$key.eq(self.$key".($m['fields'][$m['key']]['type']==='String' ? '.clone()' : '').'))';
                $now = self::nowFor($deleted);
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
        $this->renames($value, $local, $scope, $x, $class);
        return [$class,$local,"let mut $local = $value".($type[0]==='?' ? '.ok_or_else(|| laravel::Error::msg('.quote('a call on null')."))?" : '').'; '];
    }

    private array $uses = [];        // what the Rust being written does to other rows, as [model, write()]
    private array $fixed = [];       // the rows that the method being written may not change
    private array $from = [];        // local => [the other names of its row, the properties that may have given it or null for who knows, its model]
    private array $gone = [];        // the rows that are deleted, or may be, and the properties that gave one: line->order
    private array $ended = [];       // the rows deleted since the last loop or method began, on whatever way
    private array $outer = [];       // the variables that were there before the branch or the turn being written
    private bool $exits = false;     // whether the statements written last leave, and nothing runs after them

    // A write of another row, for whoever asks what a write, a method or a factory brings with it.
    private function notes(string $class, string $write): void
    {
        if ($this->label) $this->uses[] = [$class,$write]; else $this->needs[] = [$class,$write];
    }

    // A local whose value may be a row that has a name is that row too: alone, cloned, or one of what a `??` or a ternary gives.
    private function renames(string $value, string $local, array $scope, E $of, string $class): void
    {
        // The name that a pattern gives to what it found is none of these.
        $value = preg_replace('/Some\((\w+)\) => \1\b/', '', $value); $names = [];
        foreach ((new PhpParser\NodeFinder)->findInstanceOf([$of], E\Variable::class) as $one) {
            [$type, $row] = is_string($one->name) ? $scope[$one->name] ?? [null,null] : [null,null];
            if (!is_string($type) || !is_string($row) || !str_starts_with(ltrim($type, '?'), 'model:')) continue;
            $row = preg_replace('/\.clone\(\)$/', '', $row);
            if (preg_match('/(?<![\w.])'.preg_quote($row, '/').'(?!\w|\.(?!clone\(\)))/', $value)) $names[$row] = true;
        }
        $gone = array_intersect_key($names, $this->gone)!==[];
        if (array_intersect(array_keys($names), $this->fixed)) $this->fixed[] = $local;
        $paths = $this->paths($of, $scope);
        // Nothing says whose row it is: it may be any of its model.
        if ($paths===null) foreach ($scope as $one) if (is_string($one[0] ?? null) && is_string($one[1] ?? null) && ltrim($one[0], '?')==="model:$class") $names[preg_replace('/\.clone\(\)$/', '', $one[1])] = true;
        // $a = $a ?? $b
        if (isset($names[$local])) $names += array_fill_keys($this->from[$local][0] ?? [], true);
        $this->forget($local); unset($names[$local]);
        if ($gone) $this->gone[$local] = true;
        $this->from[$local] = [array_keys($names),$paths,$class];
    }

    // The properties that may have given the row that an expression gives, by the name in Rust of whose they are: `line->order`.
    // None for a row that was just read or made, which no other variable of PHP has, and null for what nobody can tell.
    private function paths(E $x, array $scope): ?array
    {
        if ($x instanceof E\Variable) return is_string($x->name) && is_string($rust=$scope[$x->name][1] ?? null) ? $this->from[preg_replace('/\.clone\(\)$/', '', $rust)][1] ?? [] : null;
        if ($x instanceof E\New_ || $x instanceof E\ConstFetch || $x instanceof E\Throw_) return [];
        if ($x instanceof E\Assign || $x instanceof E\Clone_) return $x instanceof E\Assign ? $this->paths($x->expr, $scope) : [];
        $ways = $x instanceof E\BinaryOp\Coalesce ? [$x->left,$x->right] : ($x instanceof E\Ternary ? [$x->if ?? $x->cond,$x->else] : ($x instanceof E\Match_ ? array_map(static fn($arm)=>$arm->body, $x->arms) : null));
        if ($ways!==null) {
            $all = [];
            foreach ($ways as $one) { if (($paths=$this->paths($one, $scope))===null) return null; $all = [...$all,...$paths]; }
            return array_values(array_unique($all));
        }
        if ($x instanceof E\PropertyFetch || $x instanceof E\NullsafePropertyFetch) return $this->by_property($x, $scope);
        // The end of a query, or a row that is read again.
        if (!$x instanceof E\MethodCall && !$x instanceof E\NullsafeMethodCall && !$x instanceof E\StaticCall || !$x->name instanceof Node\Identifier) return null;
        if (in_array((string)$x->name, ['load','loadMissing','refresh'], true) && !$x instanceof E\StaticCall) return $this->paths($x->var, $scope);
        if (in_array((string)$x->name, ['fresh','replicate'], true)) return [];
        if (!in_array((string)$x->name, ['first','firstOrFail','find','findOrFail','sole','create','createQuietly','forceCreate','firstOrCreate','firstOrNew','updateOrCreate','make'], true)) return null;
        for ($at = $x; $at instanceof E\MethodCall || $at instanceof E\NullsafeMethodCall; $at = $at->var) $call = $at;
        // $order->lines->first() is one of the rows that the property keeps.
        return $at instanceof E\StaticCall || isset($call) && $call->name instanceof Node\Identifier && !method_exists(Illuminate\Database\Eloquent\Collection::class, (string)$call->name) ? [] : null;
    }

    // The same, of a relation that is read as a property.
    private function by_property(E $x, array $scope): ?array
    {
        if (!$x instanceof E\PropertyFetch && !$x instanceof E\NullsafePropertyFetch || !$x->name instanceof Node\Identifier || ($class=$this->whose($x->var, $scope))===null) return null;
        $relation = $this->built($class)[$name = (string)$x->name] ?? null;
        if (!$relation instanceof R\Relation) return null;
        // chaperone(): it is the row that has this one among its own.
        foreach ($this->built($relation->getRelated()::class) as $one) if ($one instanceof R\Relation && method_exists($one, 'getInverseRelationship') && $one->getInverseRelationship()===$name) return null;
        if (!$x->var instanceof E\Variable) $on = $this->by_property($x->var, $scope);
        else $on = is_string($x->var->name) && is_string($rust=$scope[$x->var->name][1] ?? null) ? $this->known_as(preg_replace('/\.clone\(\)$/', '', $rust)) : null;
        return $on===null ? null : array_map(static fn($one)=>"$one->$name", $on);
    }

    // The model of a row, by what the variable or the relation says.
    private function whose(E $x, array $scope): ?string
    {
        if ($x instanceof E\Variable) return is_string($x->name) && is_string($type=$scope[$x->name][0] ?? null) && str_starts_with($type = ltrim($type, '?'), 'model:') ? substr($type, 6) : null;
        if (!$x instanceof E\PropertyFetch && !$x instanceof E\NullsafePropertyFetch || !$x->name instanceof Node\Identifier || ($class=$this->whose($x->var, $scope))===null) return null;
        $relation = $this->built($class)[(string)$x->name] ?? null;
        return $relation instanceof R\Relation ? $relation->getRelated()::class : null;
    }

    // Every name of a row: its own, those of the variables that are it, and the properties that gave it.
    private function known_as(string $row, array $seen = []): array
    {
        if (isset($seen[$row])) return [];
        $seen[$row] = true; $all = [$row,...$this->from[$row][1] ?? []];
        foreach ($this->from[$row][0] ?? [] as $one) $all = [...$all,...$this->known_as($one, $seen)];
        return array_values(array_unique($all));
    }

    // PHP keeps the row that $line->order gave after its delete, and here it would be asked for again.
    private function reads_again(E $x, array $scope): void
    {
        if (!$this->gone && !$this->pending || !$x instanceof E\PropertyFetch && !$x instanceof E\NullsafePropertyFetch) return;
        $path = implode(' or ', $paths = $this->by_property($x, $scope) ?? []);
        if (array_intersect_key(array_flip($paths), $this->gone)) throw new NoRust("it reads $path after deleting what it gave");
        if ($paths && array_any(array_keys($this->pending), fn($row)=>isset($this->from[$row]) && ($this->from[$row][1]===null || array_intersect($this->from[$row][1], $paths)))) throw new NoRust("it reads $path after setting a column of what it gave");
    }

    // A row that is deleted. $hard: and not only marked.
    private function ends(string $row, bool $hard): void
    {
        foreach ([$hard ? $row : null,...$this->from[$row][1] ?? []] as $one) if ($one!==null) $this->gone[$one] = $this->ended[$one] = true;
    }

    // A name that gets another row. The other names of the old one go on being it.
    private function forget(string $local): void
    {
        $others = $this->from[$local][0] ?? [];
        unset($this->from[$local], $this->gone[$local]);
        foreach ($this->from as $name=>[$rows]) if (in_array($local, $rows, true)) {
            $this->from[$name][0] = array_values(array_diff([...$rows,...$others], [$local,$name]));
            $others[] = $name;
        }
    }

    // What is known after two ways that end here.
    private function join(array $gone, array $from): void
    {
        $this->gone += $gone;
        foreach ($from as $name=>[$rows, $paths, $class]) {
            [$others, $more] = $this->from[$name] ?? [[],[]];
            $this->from[$name] = [array_values(array_unique([...$rows,...$others])),$paths===null || $more===null ? null : array_values(array_unique([...$paths,...$more])),$class];
        }
    }

    // The names in Rust of what a body knows.
    private static function rusts(array $scope): array
    {
        return array_map(static fn($one)=>preg_replace('/\.clone\(\)$/', '', $one[1]), array_filter($scope, static fn($one)=>is_string($one[1] ?? null)));
    }

    // Writes the body of another method, whose names are not those of the one that calls it.
    private function within(Closure $write, array $scope): string
    {
        [$gone, $from, $ended, $pending] = [$this->gone, $this->from, $this->ended, $this->pending]; $this->ended = [];
        $outer = $this->outer; $this->outer = [];
        try { $rust = $write(); } finally { $this->outer = $outer; }
        // The same row under the same name, once it is known to be there, is none of its own.
        $there = '/\blet Some\(((?:r#)?\w+)\) = \1\.as_(?:mut|ref)\(\)/';
        preg_match_all('/\blet (?:Some\()?(?:mut )?((?:r#)?\w+)/', preg_replace($there, '', $rust), $own); $own = array_flip($own[1]);
        preg_match_all($there, $rust, $kept);
        // What it set and did not save is for its caller, which has to see it.
        $sets = $this->pending!==$pending;
        if ($sets && (preg_match('/^\s*\'done/', $rust) || array_intersect_key($own+array_flip($kept[1]), array_flip(self::rusts($scope))))) throw new NoRust('it calls a method that sets columns and does not save them');
        [$this->gone, $this->from] = [array_diff_key($this->gone, $own)+array_intersect_key($gone, $own)+array_diff_key($this->ended, $own),array_diff_key($this->from, $own)+array_intersect_key($from, $own)];
        $this->ended = array_diff_key($this->ended, $own)+$ended;
        return !$sets && ($own || $kept[1]) ? "{ $rust} " : $rust;
    }

    // Whether the row may have another name: one that was given it, or a variable of PHP that the same property may have given.
    private function shares(string $row, string $class): bool
    {
        if (!empty($this->from[$row][0]) || array_any($this->from, static fn($one)=>in_array($row, $one[0], true))) return true;
        $mine = isset($this->from[$row]) ? $this->from[$row][1] : [];
        return array_any($this->from, static fn($one, $name)=>$name!==$row && !preg_match('/^(held|found)_\d+$/', $name)
            && ($one[1]===null || $mine===null ? $one[2]===$class : array_intersect($one[1], $mine)!==[]));
    }

    // The same Rust with another name for a row, and what is in quotes as it was.
    private static function instead(string $row, string $by, string $rust, ?int &$reads = null): string
    {
        return preg_replace('/"(?:[^"\\\\]|\\\\.)*"(*SKIP)(*FAIL)|(?<![\w.])'.preg_quote($row, '/').'(?=\.)/s', $by, $rust, -1, $reads);
    }

    // Whether a write of this row does nothing. PHP's object is one, whatever its names, and its row may be gone.
    private function idle(string $row, string $name, string $class): bool
    {
        if (isset($this->gone[$row])) {
            // An update() after the row is deleted gives false.
            if ($this->moment==='deleted' && $row==='row' && in_array($name, ['update()','updateQuietly()'], true) && empty($this->pending[$row])) return true;
            throw new NoRust("$name of a row that is deleted before it");
        }
        if ($this->shares($row, $class)) throw new NoRust("$name of a row that has two names");
        return false;
    }

    private function may_change(string $row): void
    {
        if (in_array($row, $this->fixed, true)) throw new NoRust($row==='self' ? 'it changes its row' : 'it changes a row that it receives, and here its caller keeps the old one');
    }

    // Whether the model has trash() and restore().
    private static function trashable(array $m): bool
    {
        $deleted = $m['soft'] ? $m['fields'][$m['soft']] ?? null : null;
        return $deleted && $m['whole']!==[] && $deleted['type']==='Timestamp' && $deleted['nullable'];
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
        $this->may_change($row);
        $this->idle($row, "a new $name", $m['class']);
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
            $act = fn()=>$this->act(new E\MethodCall(new E\Variable($local), $x->name, $x->args), $inner, []);
            // The variable itself changes.
            if ($x->var instanceof E\Variable && preg_match('/^(?:r#)?\w+$/', $own=preg_replace('/\.clone\(\)$/', '', $value))) {
                // What is known of it is known of this name, and a write of it is refused there.
                $known = $this->from[$own] ?? [[],[],substr($type, 7)]; unset($this->from[$own]);
                $this->from[$local] = [[...$known[0],...array_keys(array_filter($this->from, static fn($one)=>in_array($own, $one[0], true)))],$known[1],$known[2]];
                $fixed = in_array($own, $this->fixed, true); $gone = isset($this->gone[$own]);
                if ($fixed) $this->fixed[] = $local;
                if ($gone) $this->gone[$local] = true;
                $rust = $act(); $this->from[$own] = $known;
                if (isset($this->gone[$local]) && !$gone) $this->ends($own, true);
                if ($fixed) return "if let Some($local) = $own.as_ref() { $rust} ";
                $old = 'old_'.(++$this->labels);
                // What it gives may come from the row itself.
                $rust = self::instead($own, $old, $rust, $reads);
                return ($reads ? "let $old = $own.clone(); " : '')."if let Some($local) = $own.as_mut() { $rust} ";
            }
            $this->renames($value, $local, $scope, $x->var, substr($type, 7));
            return "if let Some(mut $local) = $value { ".$act().'} ';
        }
        if ($x instanceof E\Assign && $x->var instanceof E\PropertyFetch && $x->var->name instanceof Node\Identifier && $x->var->var instanceof E\Variable && ($on=$this->holds($x->var->var, $scope))) {
            $m = $this->models[$on[0]]; $name = (string)$x->var->name;
            $field = $m['fields'][$name] ?? throw new NoRust("$name is no column");
            [$given, $others] = $this->taken($m, $name, $x->expr, $scope); $rust = '';
            foreach ([$name=>$given]+$others as $to=>$one) $rust .= $this->pend($m, $m['fields'][$to], $on[1], $this->exact($m['fields'][$to], ...$one), false);
            return $rust;
        }
        if ($x instanceof E\Assign || !$x instanceof E\MethodCall || !$x->name instanceof Node\Identifier) return null;
        $name = (string)$x->name;
        if ($name==='each' || $x->var instanceof E\PropertyFetch && (string)($x->var->name instanceof Node\Identifier ? $x->var->name : '')==='each') {
            // ->each(fn ($child) => $child->delete()) and ->each->delete()
            if ($name==='each') {
                [$list, $does] = [$x->var, $x->args[0]->value];
                if (!$does instanceof E\Closure && !$does instanceof E\ArrowFunction || count($does->params)!==1) throw new NoRust('each() without a closure of one parameter');
                if (array_intersect($this->gives($does, '', ''), ['false','bool'])) throw new NoRust('a false that may end its each()');
                return $this->loop($list, $does->params[0]->var->name, $does instanceof E\ArrowFunction ? [new T\Expression($does->expr)] : $does->stmts, $scope, $does);
            }
            return $this->loop($x->var->var, 'one', [new T\Expression(new E\MethodCall(new E\Variable('one'), $x->name, $x->args))], $scope);
        }
        if (in_array($name, ['load','loadMissing','loadCount','unsetRelation','setRelation'], true) && ($on=$this->holds($x->var, $scope))) {
            // From here on the property gives that very row.
            if ($name==='setRelation') {
                $given = $x->args[1]->value ?? null; $class = $given ? $this->whose($given, $scope) : null;
                $gives = $this->built($on[0])[(string)$this->constant($x->args[0]->value)] ?? null;
                if (!$given instanceof E\Variable && !$given instanceof E\ConstFetch && ($class!==null || $gives instanceof R\BelongsTo || $gives instanceof R\HasOne || $gives instanceof R\MorphOne)) throw new NoRust('it calls setRelation() with a row that has no name');
                if ($class!==null) {
                    $row = preg_replace('/\.clone\(\)$/', '', $scope[$given->name][1]); $this->from[$row] ??= [[],[],$class];
                    if ($this->from[$row][1]!==null) foreach ($this->known_as($on[1]) as $one) $this->from[$row][1][] = "$one->".$this->constant($x->args[0]->value);
                }
            }
            return '';
        }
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
        if ($this->idle($rust, "$name()", $class)) {
            // PHP works out what it gives all the same.
            if (str_contains($this->setters($class, $this->given($class, $x->args[0]->value ?? throw new NoRust('update() of nothing'), $scope, 'fill', array_keys($m['fields']))), '.await')) throw new NoRust("it calls $name() on a row that it deleted");
            return $before;
        }
        if ($m['soft'] || !in_array($name, ['delete','deleteQuietly','forceDelete'], true)) $this->may_change($rust);
        $later = $quiet ? $this->quietlyWrites($class) : '';
        switch ($name) {
            case 'update': case 'updateQuietly': case 'save': case 'saveQuietly':
                $set = '';
                foreach ($this->pending[$var] ?? [] as $column=>$local) $set .= '.'.self::ident($m['fields'][$column]['field'])."($local)";
                unset($this->pending[$var]);
                if (str_starts_with($name, 'update')) $set .= $this->setters($class, $this->given($class, $x->args[0]->value ?? throw new NoRust('update() of nothing'), $scope, 'fill', array_keys($m['fields'])));
                if ($set!=='') $this->notes($class, $quiet ? 'updateQuietly()' : 'update()');
                // Laravel writes nothing when nothing changed, and laravel-rust neither.
                // What it gives may come from the row itself, which is changing.
                $own = 'old_'.(++$this->labels); $set = self::instead($rust, $own, $set, $reads);
                if ($reads) $before .= "let $own = $rust.clone(); ";
                return $set==='' ? $before : "$before$rust.update()$set$later.await?; ";
            case 'increment': case 'decrement': case 'incrementQuietly': case 'decrementQuietly':
                if (count($x->args)>2) throw new NoRust("it calls $name()");
                if (app('events')->hasListeners("eloquent.saved: $class")) throw new NoRust("$name() of a {$m['name']} says `updated` and not `saved`, and here it says both");
                $field = $m['fields'][$this->constant($x->args[0]->value)] ?? throw new NoRust('no such column');
                if ($field['nullable']) throw new NoRust("$name() of a column that may be null");
                if (!$quiet) $this->notes($class, 'update()');
                $by = isset($x->args[1]) ? $this->fit(['nullable'=>false]+$field, ...$this->typed($x->args[1]->value, $scope)) : '1';
                return "$before$rust.".(str_starts_with($name, 'inc') ? 'increment' : 'decrement')."({$m['name']}::".self::ident($field['field']).", $by)$later.await?; ";
            case 'delete': case 'deleteQuietly':
                if ($quiet && $m['soft']) throw new NoRust('it deletes without events');
                if ($m['soft'] && !self::trashable($m)) throw new NoRust("it deletes a {$m['name']}, which has no soft delete here");
                $this->notes($class, $quiet ? 'deleteQuietly()' : 'delete()');
                $this->ends($rust, !$m['soft']);
                // PHP's object stays when its row goes.
                return $before.$rust.($quiet ? '.clone().delete_quietly()' : ($m['soft'] ? '.trash()' : '.clone().delete()')).'.await?; ';
            case 'forceDelete': $this->notes($class, 'forceDelete()'); $this->ends($rust, true); return "$before$rust.clone().delete().await?; ";
            case 'restore': $this->notes($class, 'restore()'); return self::trashable($m) ? "$before$rust.restore().await?; " : throw new NoRust('it calls restore()');
            case 'touch': $this->notes($class, 'update()'); $at = $m['fields'][$m['model']->getUpdatedAtColumn()] ?? throw new NoRust('it calls touch()'); return "$before$rust.update().".self::ident($at['field']).'('.self::nowFor($at).').await?; ';
            case 'refresh': return "$before$rust.refresh().await?; ";
        }
        throw new NoRust("it calls $name()");
    }

    // The soft delete of the rows of a query, which runs no events in PHP either.
    private function trashes(array $m, string $query): string
    {
        $now = self::nowFor(...);
        $deleted = $m['fields'][$m['soft']]; $stamp = $m['model']->usesTimestamps() ? $m['fields'][$m['model']->getUpdatedAtColumn()] ?? null : null;
        return "$query.update().".self::ident($deleted['field']).'('.$now($deleted).')'.($stamp ? '.'.self::ident($stamp['field']).'('.$now($stamp).')' : '').'.await?';
    }

    // Writes a branch, which has to save the columns that it sets.
    private function branch(array $statements, array &$scope): string
    {
        $before = $this->pending;
        [$gone, $from] = [$this->gone, $this->from];
        $outer = $this->outer; $this->outer = $scope;
        try { $rust = $this->acts($statements, $scope); } finally { $this->outer = $outer; }
        // What follows a branch that leaves is what did not go through it.
        if ($this->exits) [$this->gone, $this->from] = [$gone, $from]; else $this->join($gone, $from);
        if ($this->pending!==$before) throw new NoRust('it sets columns in a branch and saves them after it');
        return $rust;
    }

    // A loop over rows of the database.
    private function loop(E $list, string $variable, array $statements, array $scope, ?E $closure = null): string
    {
        $this->reads_again($list, $scope);
        [$class, $rows] = $this->many($list, $scope) ?? throw new NoRust('a loop over a list that is not constant');
        $local = $this->local($variable, $scope);
        $inner = [$variable=>["model:$class",$local]]+$scope;
        // `return` in the closure of each() leaves that turn alone.
        $ended = $this->ended; $this->ended = [];
        $this->forget($local);
        // $order->lines gives the same rows each time, and a query gives new ones.
        $this->from[$local] = [[],$list instanceof E\PropertyFetch ? (($all=$this->by_property($list, $scope))===null ? null : array_map(static fn($one)=>"$one->*", $all)) : ($list instanceof E\MethodCall || $list instanceof E\StaticCall ? [] : null),$class];
        $own = $this->from[$local][1] ?? [];
        $outer = $this->outer; $this->outer = $scope; $own_ = '';
        try {
            if ($closure) { $own_ = $this->lent($closure, $statements, $inner, $shared, $variable); $this->outer = $shared+array_diff_key($scope, self::changes($statements, $scope)); }
            $body = $own_.$this->turn(fn()=>$closure ? $this->labelled(fn()=>$this->acts($statements, $inner)) : $this->acts($statements, $inner));
        } finally { $this->outer = $outer; }
        // The next turn, and what follows, would find it gone.
        $of = (isset($this->ended[$local]) || array_intersect_key($this->ended, array_flip($own))) && $list instanceof E\PropertyFetch ? $this->by_property($list, $scope) ?? [] : [];
        if (array_intersect(array_map(static fn($one)=>strtok((string)$one, '-'), array_filter(array_keys($this->ended), static fn($one)=>!array_any($own, static fn($mine)=>$one===$mine || str_starts_with($one, "$mine->")))), array_diff(self::rusts($scope), [$local]))) throw new NoRust('a loop that deletes a row that is not its own');
        $this->ended += $ended; $this->forget($local);
        foreach ($of as $one) $this->gone[$one] = $this->ended[$one] = true;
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
        // detach() looks at them, and attach() writes its values.
        if (self::pivoted($relation, (string)$x->name==='detach' ? ['pivotWheres','pivotWhereIns','pivotWhereBetweens','pivotWhereNulls'] : ['pivotValues'])) throw new NoRust('it filters its pivot');
        $table = $this->beside($m, $related, $rust, 'laravel::db::table('.quote($this->place($related['on']!==null ? $related : $m, $relation->getTable())).')');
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
        if ($relation->withTimestamps) foreach ([$relation->createdAt(),$relation->updatedAt()] as $column) $stamps .= '.set('.quote($column).', '.$this->stampOf($m, $relation->getTable(), $column).')';
        // All of them at once: one that the database refuses leaves none.
        $rows = array_map(static fn($id)=>'laravel::db::Values::new().set('.quote($relation->getForeignPivotKeyName()).", $own).set(".quote($relation->getRelatedPivotKeyName()).", $id)".($type ? '.set('.quote($type[0]).", {$type[1]})" : '').$stamps, $ids);
        return $before.($rows ? "$table.insert([".implode(', ', $rows).']).await?; ' : '');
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
        // It is true from after `forceDeleting` to before `forceDeleted`.
        if ($name==='isForceDeleting') return ['const',in_array($this->moment, ['deleting','deleted'], true) && in_array($this->event, ['deleting','deleted'], true)];
        if (in_array($name, ['wasChanged','isDirty'], true)) {
            if ($this->moment==='created' && $name==='wasChanged') return ['const',false];
            // What restore() has just saved.
            if ($this->moment==='restored' && $name==='wasChanged') {
                $changed = array_filter([$m['soft'],$m['model']->usesTimestamps() ? $m['model']->getUpdatedAtColumn() : null]); $asks = [];
                foreach ($x->args as $arg) array_push($asks, ...(array)$this->constant($arg->value));
                $this->skip($m['class'], 'difference', 'restore', 'restoring a row that is not deleted changes nothing in PHP, which runs no `updated` and says so to `restored`, and here it is told as any other');
                if ($asks && !in_array($m['soft'], $asks, true) && array_intersect($asks, $changed)) throw new NoRust('it asks whether restoring changed the time of the last change, which the clock says');
                return ['const',!$asks || in_array($m['soft'], $asks, true)];
            }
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
            if ($name==='getOriginal') $this->shown($m, $field['column'], null);
            if ($this->moment==='created') {
                // What a model has before it is filled.
                $value = $m['model']->newInstance()->$name($field['column']);
                return $value===null || is_scalar($value) || $value instanceof BackedEnum ? ['const',$value] : throw new NoRust("it asks $name() of {$field['column']}, whose default is a ".get_debug_type($value));
            }
            $type = 'column:'.($field['nullable'] ? '?' : '').$field['type'];
            $old = $this->moment!=='updated' ? "row.$own.clone()" : "(if changes.has({$m['name']}::$own) { changes.old({$m['name']}::$own).clone() } else { row.$own.clone() })";
            return [$type,$name==='getOriginal' ? $this->showsDay($m, $field, $old, $field['nullable']) : $old];
        }
        return null;
    }
}
