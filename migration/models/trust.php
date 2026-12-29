<?php
// What a test may trust of each model: `models` in report.json, and the answer to `models --safe OUT NAME...`.

trait Trust
{
    private array $facts = [];       // what is translated: [model, kind, name, Rust, who]
    private array $needed = [];      // model => definition and states => the factories that each one uses

    // $writes: what it does to other rows, or to its own, as [model, write()], and the attributes that it reads, as [model, .attribute].
    private function good(string $class, string $kind, string $name, ?string $rust = null, ?string $by = null, array $writes = []): void
    {
        $this->facts[] = [$class,$kind,$name,$rust,$by,array_values(array_unique($writes, SORT_REGULAR))];
    }

    // Everything about each model, translated or not and why.
    private function trust(): array
    {
        $left = $good = $found = [];
        foreach ($this->report as $line) $left[$line['model']][$line['kind']][] = [$line['name'],$line['why']];
        foreach ($this->facts as [$class,$kind,$name,$rust,$by,$writes]) $good[$class][$kind][] = [$name,$rust,$by,$writes];
        foreach ($this->models as $class=>$m) {
            $events = $methods = [];
            foreach ($good[$class]['events'] ?? [] as [$name,$_,$by,$writes]) $events[$name][] = ['by'=>$by,'translated'=>true]+($writes ? ['writes'=>$writes] : []);
            foreach ($left[$class]['events'] ?? [] as [$name,$why]) { $at = strpos($why, ': '); $events[$name][] = ['by'=>$at ? substr($why, 0, $at) : $why,'translated'=>false,'why'=>$at ? substr($why, $at+2) : $why]; }
            ksort($events);
            $both = static function (string ...$kinds) use ($good, $left, $class): object {
                $all = [];
                foreach ($kinds as $kind) {
                    foreach ($good[$class][$kind] ?? [] as [$name,$rust,$_,$writes]) $all[$name] = ['translated'=>true]+($rust===null ? [] : ['rust'=>$rust])+($writes ? ['writes'=>$writes] : []);
                    foreach ($left[$class][$kind] ?? [] as [$name,$why]) $all[$name] = ['translated'=>false,'why'=>$why];
                }
                ksort($all);
                return (object)$all;
            };
            $casts = [];
            foreach ($m['model']->getCasts() as $column=>$cast) if (isset($m['columns'][$column])) $casts[$column] = ['cast'=>is_string($cast) ? $cast : get_debug_type($cast),'rust'=>$m['fields'][$column]['type'] ?? null,'translated'=>true];
            foreach ($left[$class]['cast'] ?? [] as [$column,$why]) $casts[$column] = ['translated'=>false,'why'=>"$why. A test that gives it gives what the row stores"]+($casts[$column] ?? []);
            foreach ($left[$class]['column'] ?? [] as [$column,$why]) $casts[$column] = ['translated'=>false,'why'=>$why];
            ksort($casts);
            $factory = null;
            if (isset($this->makers[$class])) {
                $whys = array_values(array_unique(array_map(static fn($one)=>$one[1], array_filter($left[$class]['factory'] ?? [], static fn($one)=>$one[0]===$class))));
                $states = [];
                foreach ($this->needed[$class] ?? [] as $state=>$needs) if ($state!=='definition') $states[$state] = ['translated'=>true,'rust'=>Illuminate\Support\Str::snake($state),'needs'=>$needs];
                $after = [];
                foreach ($left[$class]['state'] ?? [] as [$state,$why]) if ($state==='configure') $after[] = $why; else $states[$state] = ['translated'=>false,'why'=>$why];
                // A state that nobody could look at, as its definition has no Rust.
                foreach ($this->making($class) as $state=>$method) if ($method->isPublic() && !isset($states[$state]) && !in_array($state, ['definition','configure'], true)) $states[$state] = ['translated'=>false,'why'=>'its factory is not translated'];
                ksort($states);
                $factory = ['class'=>$this->makers[$class],'translated'=>isset($this->needed[$class]['definition']),...($whys && !isset($this->needed[$class]['definition']) ? ['why'=>implode('; ', $whys)] : []),'needs'=>$this->needed[$class]['definition'] ?? [],'leaves'=>$after,'states'=>(object)$states];
            }
            $around = [];
            foreach ($left[$class]['write'] ?? [] as [$write,$why]) $around[$write][] = $why;
            $found[$class] = ['rust'=>$m['name'],'table'=>$m['place'],'connection'=>$m['on'],'database'=>$m['model']->getConnection()->getName(),'kept'=>$m['kept'] ?? null,'around'=>(object)$around,'tenant'=>$m['tenant'],'events'=>(object)$events,'defaults'=>$both('default'),'casts'=>(object)$casts,
                'columns'=>array_keys($m['fields']),'accessors'=>$both('accessor'),'mutators'=>$both('setter'),'methods'=>$both('method'),'relations'=>$both('relation'),'scopes'=>$both('scope'),'factory'=>$factory,
                'differences'=>array_map(static fn($one)=>['name'=>$one[0],'why'=>$one[1]], $left[$class]['difference'] ?? [])];
        }
        return $found;
    }
}

// Whether a test may count on some names: [name => [safe, why it is not, what to mind]].
final class Trusted
{
    // What each write says, in PHP.
    private const array WRITES = ['create'=>['saving','creating','created','saved'],'update'=>['saving','updating','updated','saved'],'delete'=>['deleting','trashed','deleted'],
        'restore'=>['restoring','saving','updating','updated','saved','restored'],'forceDelete'=>['forceDeleting','deleting','deleted','forceDeleted']];

    public function __construct(private array $report) {}

    public function ask(string $name): array
    {
        $this->seen = [];
        $answer = $this->asked($name);
        // Files that every model uses.
        return $this->answer([...array_map(static fn($file)=>"$file is written by hand, and nothing here knows what it does", $this->report['kept'] ?? []),...$answer['why']], $answer['but']);
    }

    private function asked(string $name): array
    {
        $name = ltrim(trim($name), '\\');
        if (!preg_match('/^([\w\\\\]+?)(?:(::|\.)\$?(\w+)(?:\(\))?(?:->|::|\.)?(\w*)(?:\(\))?)?$/', $name, $part)) return $this->answer(["`$name` is no name of a model, a factory, a method, a state or an attribute"]);
        [, $class, $sign, $member, $state] = $part+['','','','',''];
        [$found, $factory] = $this->model($class);
        if ($found===null) return $this->answer([$factory]);
        if ($factory) return $member==='' || $member==='new' ? $this->factory($found, $state ?: 'definition') : $this->factory($found, $member);
        if ($member==='') { $all = array_map(fn($write)=>$this->writes($found, $write), array_keys(self::WRITES)); return $this->answer(array_merge(...array_column($all, 'why')), array_merge(...array_column($all, 'but'))); }
        if ($member==='factory') return $this->factory($found, $state ?: 'definition');
        if ($sign==='::' && isset(self::WRITES[$member])) return $this->writes($found, $member);
        return $this->member($found, $member, $sign==='.' ? ['accessors','mutators','casts','columns','relations'] : ['methods','scopes','relations','accessors']);
    }

    private function answer(array $why, array $but = []): array
    {
        return ['safe'=>!$why,'why'=>array_values(array_unique($why)),'but'=>array_values(array_unique($but))];
    }

    // [the model's class, whether the name is of its factory], or [null, why there is none].
    private function model(string $name): array
    {
        $is = static fn(string $class)=>$class===$name || !str_contains($name, '\\') && preg_match('/(^|\\\\)'.preg_quote($name, '/').'$/', $class)===1;
        foreach ([false,true] as $factory) {
            $found = array_keys(array_filter($this->report['models'], static fn($one, $class)=>$factory ? $one['factory'] && $is($one['factory']['class']) : $is((string)$class), ARRAY_FILTER_USE_BOTH));
            // The one that has the plain name in Rust.
            if (count($found)>1 && !$factory && ($plain=array_values(array_filter($found, fn($one)=>$this->report['models'][$one]['rust']===$name)))) $found = $plain;
            if (count($found)>1) return [null,'several are called `'.$name.'`: '.implode(', ', $found)];
            if ($found) return [$found[0],$factory];
        }
        foreach ($this->report['left'] as $line) if (in_array($line['kind'], ['model','failed'], true) && $is($line['model'])) return [null,"{$line['model']} is not translated: {$line['why']}"];
        return [null,"no model or factory is called `$name`"];
    }

    private array $seen = [];      // the writes, factories and states that the question has gone through

    // What something writes or reads besides, as [model, write()], [model, state of its factory] or [model, .attribute].
    private function besides(array $writes, array &$why, array &$but): void
    {
        foreach ($writes as [$class,$one]) {
            if ($one[0]==='.') {
                // An attribute that it reads.
                if (isset($this->seen["$class $one"])) continue;
                $this->seen["$class $one"] = true;
                $found = $this->member($class, substr($one, 1), ['accessors']);
            } else $found = str_ends_with($one, '()') ? $this->writes($class, substr($one, 0, -2)) : $this->factory($class, $one);
            array_push($why, ...$found['why']); array_push($but, ...$found['but']);
        }
    }

    // Whether a write leaves the rows that PHP leaves.
    private function writes(string $class, string $write): array
    {
        if (isset($this->seen["$class $write()"])) return $this->answer([]);
        $this->seen["$class $write()"] = true;
        $m = $this->report['models'][$class]; $why = $but = [];
        // What is around the write runs all the same without its events.
        $quiet = str_ends_with($write, 'Quietly');
        if ($quiet) { foreach ($m['around'][$write] ?? [] as $one) $why[] = "$class: $one"; $write = substr($write, 0, -7); }
        if ($m['kept'] ?? null) $why[] = "$class: {$m['kept']} is written by hand, and nothing here knows what it does";
        foreach ($m['around'][$write] ?? [] as $one) $why[] = "$class: $one";
        foreach ($quiet ? [] : self::WRITES[$write] as $event) foreach ($m['events'][$event] ?? [] as $one) {
            if (!$one['translated']) $why[] = "$class: what {$one['by']} does on `$event` is not translated: {$one['why']}";
            else $this->besides($one['writes'] ?? [], $why, $but);
        }
        if (in_array($write, ['create','update'], true)) foreach ($m['casts'] as $name=>$one) if (!$one['translated']) $but[] = "$class: `$name` is not translated: {$one['why']}";
        if (in_array($write, ['create','update','restore'], true)) {
            foreach ($m['mutators'] as $name=>$one) if (!$one['translated']) $why[] = "$class: the mutator of `$name` is not translated: {$one['why']}";
            foreach ($write==='create' ? $m['defaults'] : [] as $name=>$one) if (!$one['translated']) $why[] = "$class: the default of `$name` is not translated: {$one['why']}";
        }
        foreach ($m['differences'] as $one) if (in_array($one['name'], [...self::WRITES[$write],$write,'key','every write'], true)) $but[] = "$class: {$one['why']}";
        foreach ($this->report['left'] as $line) if ($line['kind']==='difference' && $line['model']==="connection {$m['database']}") $but[] = "{$line['model']}: {$line['why']}";
        return $this->answer($why, $but);
    }

    // A factory, with every other that it creates rows with.
    private function factory(string $class, string $state): array
    {
        $why = $but = []; $ask = [[$class,$state,true]];
        while ($ask) {
            [$model, $one, $first] = array_shift($ask);
            if ($one[0]==='.' || str_ends_with($one, '()')) { $this->besides([[$model,$one]], $why, $but); continue; }
            if (isset($this->seen["$model $one"])) continue;
            $this->seen["$model $one"] = true;
            $factory = $this->report['models'][$model]['factory'] ?? null;
            if (!$factory) { $why[] = "$model has no factory"; continue; }
            $part = $one==='definition' ? $factory : $factory['states'][$one] ?? null;
            if (!$part) { $why[] = "{$factory['class']} has no state `$one`"; continue; }
            if (!$part['translated']) { $why[] = "$model: ".($one==='definition' ? 'its factory' : "the state `$one`").' is not translated: '.($part['why'] ?? 'its definition is not'); if ($first) continue; }
            foreach ($part['needs'] ?? [] as $need) $ask[] = [$need[0],$need[1],false];
            foreach ($one==='definition' ? [] : $this->report['models'][$model]['differences'] as $two) if ($two['name']===$one) $but[] = "$model: $one: {$two['why']}";
            if ($one!=='definition') { $ask[] = [$model,'definition',$first]; continue; }
            foreach ($factory['leaves'] as $left) $why[] = "$model: what configure() does is not translated: $left";
            $write = $this->writes($model, 'create');
            array_push($why, ...$write['why']); array_push($but, ...$write['but']);
            foreach ($this->report['models'][$model]['differences'] as $two) if ($two['name']==='configure' || str_contains($two['why'], 'recycle()')) $but[] = "$model: {$two['name']}: {$two['why']}";
        }
        return $this->answer($why, $but);
    }

    private function member(string $class, string $name, array $where): array
    {
        $m = $this->report['models'][$class]; $why = $but = []; $found = false;
        if ($m['kept'] ?? null) $why[] = "$class: {$m['kept']} is written by hand, and nothing here knows what it does";
        $snake = strtolower((string)preg_replace('/(?<!^)[A-Z]/', '_$0', $name));
        foreach ($where as $kind) {
            if ($kind==='columns') { $found = $found || in_array($name, $m['columns'], true); continue; }
            foreach (array_unique([$name,$snake,'scope'.ucfirst($name),'get'.str_replace('_', '', ucwords($name, '_')).'Attribute',lcfirst(str_replace('_', '', ucwords($name, '_')))]) as $one) {
                if (!isset($m[$kind][$one])) continue;
                $found = true;
                if (!$m[$kind][$one]['translated']) $why[] = "$class: `$name` is not translated: {$m[$kind][$one]['why']}";
                // Its writes say their own events.
                else $this->besides($m[$kind][$one]['writes'] ?? [], $why, $but);
            }
        }
        if (!$found) $why[] = "$class has no `$name` here: it is of a package, or nothing";
        foreach ($m['differences'] as $one) if ($one['name']===$name || $one['name']===$snake || $one['name']==='global scope' && in_array('scopes', $where, true)) $but[] = "$class: {$one['why']}";
        return $this->answer($why, $but);
    }
}
