<?php
// What is around a write of a model that no listener says: its own save(), what it touches, its own events and the ids that it makes.
use Illuminate\Support\Str;

trait Around
{
    // The methods of Eloquent that write a row => the writes that go through each.
    private const array THROUGH = ['save'=>['create','update','restore'],'create'=>['create'],'update'=>['update'],'fill'=>['create','update'],'setAttribute'=>['create','update'],'performInsert'=>['create'],'performUpdate'=>['update','restore'],
        'finishSave'=>['create','update','restore'],'saveQuietly'=>['updateQuietly'],'updateQuietly'=>['updateQuietly'],'deleteQuietly'=>['deleteQuietly'],
        'delete'=>['delete','forceDelete'],'forceDelete'=>['forceDelete'],'restore'=>['restore'],'performDeleteOnModel'=>['delete','forceDelete'],'runSoftDelete'=>['delete']];

    // Whether a method that a model has is Laravel's, and not of the application or of a package.
    private static function laravels(string $class, string $method): bool
    {
        return str_contains(str_replace('\\', '/', (string)(new ReflectionMethod($class, $method))->getFileName()), 'laravel/framework/');
    }

    private function around(string $class): void
    {
        $m = $this->models[$class]; $model = $m['model'];
        foreach (self::THROUGH as $method=>$writes) {
            if (!method_exists($class, $method) || self::laravels($class, $method)) continue;
            $rewrites = $method==='setAttribute' && array_any(array_keys($m['fields']), fn($name)=>$this->rewrites($m, (string)$name));
            foreach ($writes as $write) if ($rewrites) $this->skip($class, 'difference', $write, 'its own setAttribute() stores another thing than it is given: only what the application gives as a constant goes through it here');
                else $this->skip($class, 'write', $write, "it has a $method() of its own, which nothing here runs");
        }
        if ($touches=$model->getTouchedRelations()) foreach (['create','update','delete','restore','forceDelete'] as $write) $this->skip($class, 'write', $write, 'it touches '.implode(' and ', $touches).', and here nothing does');
        if ($m['soft'] && !self::trashable($m)) foreach (['delete','restore'] as $write) $this->skip($class, 'write', $write, "its {$m['soft']} is no date that may be null, so it has no trash() or restore() here");
        // $dispatchesEvents: Laravel says them before the listeners of the model.
        foreach ($model->dispatchesEvents() as $event=>$says) if (is_string($says) && array_any([$says,...(class_exists($says) ? class_implements($says) : [])], static fn($one)=>app('events')->hasListeners($one))) $this->skip($class, 'events', $event, "$says: what listens to it is not translated");
        $this->overheard($class);
    }

    // Listeners of many models at once: eloquent.* and eloquent.created: *.
    private function overheard(string $class): void
    {
        $dispatcher = app('events');
        if (!property_exists($dispatcher, 'wildcards')) return;
        foreach ((new ReflectionProperty($dispatcher, 'wildcards'))->getValue($dispatcher) as $pattern=>$listeners) {
            foreach (['creating','created','saving','updating','updated','saved','forceDeleting','deleting','trashed','deleted','restoring','restored','forceDeleted'] as $event) {
                if (!Str::is($pattern, "eloquent.$event: $class")) continue;
                foreach ($listeners as $listener) {
                    $one = is_array($listener) ? (is_object($listener[0] ?? null) ? $listener[0]::class : (string)($listener[0] ?? '')) : (is_string($listener) ? explode('@', $listener)[0] : null);
                    $own = $listener instanceof Closure ? $this->own((string)(new ReflectionFunction($listener))->getFileName()) : ($one!==null && $this->mine($one));
                    if ($own) $this->skip($class, 'events', $event, ($one ?? 'a closure')." on `$pattern`: what listens to many models is not translated");
                    else $this->skip($class, 'difference', 'every write', ($one ?? 'a package')." listens to `$pattern` in PHP, and here nothing does");
                }
            }
        }
    }

    // The ids that a new row gets beside its key, between `saving` and `creating`.
    private function ids(array $m): string
    {
        $model = $m['model']; $rust = '';
        if (!$model->usesUniqueIds()) return '';
        foreach ($model->uniqueIds() as $column) {
            $field = $m['fields'][$column] ?? null;
            // Laravel gives it as any other value.
            if ($field && ($this->mutates($m, $column) || $this->rewrites($m, $column) || ucfirst($cast=(string)($model->getCasts()[$column] ?? ''))===$cast && class_exists(explode(':', $cast)[0]))) { $this->skip($m['class'], 'write', 'create', "it gives each new row its $column, which the model changes in PHP"); continue; }
            if ($column===$m['key'] && $column===$model->getKeyName()) continue;
            $made = basename((string)(new ReflectionMethod($model, 'newUniqueId'))->getFileName());
            $value = !self::laravels($model::class, 'newUniqueId') ? null : match ($made) { 'HasUlids.php'=>'laravel::str::ulid().to_string().to_lowercase()', default=>'laravel::str::uuid7()' };
            if (!$field || $value===null || !in_array($field['type'], ['String','Uuid'], true) || $field['type']==='Uuid' && $made==='HasUlids.php') { $this->skip($m['class'], 'write', 'create', "it gives each new row its $column, which here nothing does"); continue; }
            if ($field['type']==='String' && $made!=='HasUlids.php') $value .= '.to_string()';
            if ($field['nullable']) $value = "Some($value)";
            $target = "{$m['name']}::".self::ident($field['field']);
            // PHP's empty().
            $empty = 'is_none_or(|one| matches!(one.as_str(), "" | "0"))';
            $none = $field['type']==='Uuid' ? ($field['nullable'] ? 'is_none_or(Option::is_none)' : 'is_none()') : ($field['nullable'] ? "is_none_or(|one| one.as_ref().$empty)" : $empty);
            $rust .= "        if draft.get($target).$none {\n            draft.set($target, $value);\n        }\n";
            $this->done('unique ids');
        }
        return $rust;
    }
}
