<?php
// What a test may trust of each model: `models` in report.json, and the answer to `models --safe OUT NAME...`.

trait Trust
{
    private array $facts = [];       // what is translated: [model, kind, name, Rust, who]
    private array $needed = [];      // model => definition and states => the factories that each one uses

    private function good(string $class, string $kind, string $name, ?string $rust = null, ?string $by = null): void
    {
        $this->facts[] = [$class,$kind,$name,$rust,$by];
    }

    // Everything about each model, translated or not and why.
    private function trust(): array
    {
        $left = $good = $found = [];
        foreach ($this->report as $line) $left[$line['model']][$line['kind']][] = [$line['name'],$line['why']];
        foreach ($this->facts as [$class,$kind,$name,$rust,$by]) $good[$class][$kind][] = [$name,$rust,$by];
        foreach ($this->models as $class=>$m) {
            $events = $methods = [];
            foreach ($good[$class]['events'] ?? [] as [$name,$_,$by]) $events[$name][] = ['by'=>$by,'translated'=>true];
            foreach ($left[$class]['events'] ?? [] as [$name,$why]) { $at = strpos($why, ': '); $events[$name][] = ['by'=>$at ? substr($why, 0, $at) : $why,'translated'=>false,'why'=>$at ? substr($why, $at+2) : $why]; }
            ksort($events);
            $both = static function (string ...$kinds) use ($good, $left, $class): object {
                $all = [];
                foreach ($kinds as $kind) {
                    foreach ($good[$class][$kind] ?? [] as [$name,$rust]) $all[$name] = ['translated'=>true]+($rust===null ? [] : ['rust'=>$rust]);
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
            $found[$class] = ['rust'=>$m['name'],'table'=>$m['place'],'connection'=>$m['on'],'tenant'=>$m['tenant'],'events'=>(object)$events,'defaults'=>$both('default'),'casts'=>(object)$casts,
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

    // Whether a write leaves the rows that PHP leaves.
    private function writes(string $class, string $write): array
    {
        $m = $this->report['models'][$class]; $why = $but = [];
        foreach (self::WRITES[$write] as $event) foreach ($m['events'][$event] ?? [] as $one) if (!$one['translated']) $why[] = "$class: what {$one['by']} does on `$event` is not translated: {$one['why']}";
        if (in_array($write, ['create','update','restore'], true)) {
            foreach ($m['mutators'] as $name=>$one) if (!$one['translated']) $why[] = "$class: the mutator of `$name` is not translated: {$one['why']}";
            foreach ($write==='create' ? $m['defaults'] : [] as $name=>$one) if (!$one['translated']) $why[] = "$class: the default of `$name` is not translated: {$one['why']}";
        }
        foreach ($m['differences'] as $one) if (in_array($one['name'], [...self::WRITES[$write],'key'], true)) $but[] = "$class: {$one['why']}";
        return $this->answer($why, $but);
    }

    // A factory, with every other that it creates rows with.
    private function factory(string $class, string $state): array
    {
        $why = $but = $seen = []; $ask = [[$class,$state,true]];
        while ($ask) {
            [$model, $one, $first] = array_shift($ask);
            if (isset($seen["$model $one"])) continue;
            $seen["$model $one"] = true;
            $factory = $this->report['models'][$model]['factory'] ?? null;
            if (!$factory) { $why[] = "$model has no factory"; continue; }
            $part = $one==='definition' ? $factory : $factory['states'][$one] ?? null;
            if (!$part) { $why[] = "{$factory['class']} has no state `$one`"; continue; }
            if (!$part['translated']) { $why[] = "$model: ".($one==='definition' ? 'its factory' : "the state `$one`").' is not translated: '.($part['why'] ?? 'its definition is not'); if ($first) continue; }
            foreach ($part['needs'] ?? [] as $need) $ask[] = [$need[0],$need[1],false];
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
        $snake = strtolower((string)preg_replace('/(?<!^)[A-Z]/', '_$0', $name));
        foreach ($where as $kind) {
            if ($kind==='columns') { $found = $found || in_array($name, $m['columns'], true); continue; }
            foreach (array_unique([$name,$snake,'scope'.ucfirst($name),'get'.str_replace('_', '', ucwords($name, '_')).'Attribute',lcfirst(str_replace('_', '', ucwords($name, '_')))]) as $one) {
                if (!isset($m[$kind][$one])) continue;
                $found = true;
                if (!$m[$kind][$one]['translated']) $why[] = "$class: `$name` is not translated: {$m[$kind][$one]['why']}";
                // A method that changes its row says the events of an update.
                elseif (str_starts_with($m[$kind][$one]['rust'] ?? '', '&mut ')) { $write = $this->writes($class, 'update'); array_push($why, ...$write['why']); array_push($but, ...$write['but']); }
            }
        }
        if (!$found) $why[] = "$class has no `$name` here: it is of a package, or nothing";
        foreach ($m['differences'] as $one) if ($one['name']===$name || $one['name']==='global scope' && in_array('scopes', $where, true)) $but[] = "$class: {$one['why']}";
        return $this->answer($why, $but);
    }
}
