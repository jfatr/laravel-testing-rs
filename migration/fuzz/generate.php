<?php
declare(strict_types=1);

// Writes Pest files of random programs for `migration/verify-fuzz.sh`.
// php generate.php SEED FILES CASES DIRECTORY APP.php [--fails=SHARE]
//
// Every program is typed and has no undefined behaviour. It is first run here with a recorder in
// the place of each check, so the checks have the values that PHP computes. A share of the
// programs has one check that is wrong on purpose.

final class Program
{
    /** @var array<string,string> variable => type */
    public array $vars = [];
    private array $fixed = [];
    private int $names = 0;
    private int $loops = 0;
    private int $depth = 0;
    private int $checks = 0;
    private bool $log = true;
    private bool $caught = false;
    private bool $repeats = false;
    // What the translator refuses, most of the time: only in some programs.
    private bool $rare;
    public array $kinds = [];
    // Checks whose failure a catch of the program would take: these are right.
    private array $safe = [];

    public function __construct(private Random\Randomizer $random, private string $id) { $this->rare = $this->chance(12); }

    // --- Choices ------------------------------------------------------------

    private function int(int $min, int $max): int { return $this->random->getInt($min,$max); }
    private function chance(int $percent): bool { return $this->int(1,100)<=$percent; }
    private function of(array $options): mixed { return $options[$this->int(0,count($options)-1)]; }
    private function fresh(string $base='v'): string { return '$'.$base.$this->names++; }

    private function var(string $type, bool $write=false): ?string
    {
        $names = array_keys(array_filter($this->vars,fn($t,$name)=>$t===$type && !($write && isset($this->fixed[$name])),ARRAY_FILTER_USE_BOTH));
        return $names ? $this->of($names) : null;
    }

    // --- Expressions --------------------------------------------------------

    private function word(): string { return "'".$this->of(['a','bc','x1','10','0','','Zed','é','a b','1e1'])."'"; }

    public function expr(string $type, int $deep=0): string
    {
        if ($deep<3 && $this->chance(45) && ($name=$this->var($type))) return $name;
        $e = fn(string $t)=>$this->expr($t,$deep+1);
        $leaf = $deep>=3 || $this->chance(25);
        $box = $this->var('box');
        switch ($type) {
            case 'int':
                if ($leaf) return (string)$this->int(-3,9);
                return $this->of([
                    fn()=>"({$e('int')} {$this->of(['+','-'])} {$e('int')})",
                    fn()=>"({$e('int')} * {$this->int(2,5)}) % 97",
                    fn()=>"intdiv({$e('int')}, {$this->int(1,4)})",
                    fn()=>"({$e('int')} {$this->of(['&','|','^'])} {$this->int(1,7)})",
                    fn()=>"({$e('bool')} ? {$e('int')} : {$e('int')})",
                    fn()=>"({$e('?int')} ?? {$e('int')})",
                    fn()=>"({$e('int')} ?: {$e('int')})",
                    fn()=>"count({$e('list')})",
                    fn()=>"array_sum({$e('list')})",
                    fn()=>"({$e('list')}[{$this->int(0,3)}] ?? {$e('int')})",
                    fn()=>"(({$e('map')})['{$this->of(['a','b','c'])}'] ?? {$this->int(0,5)})",
                    fn()=>"strlen({$e('str')})",
                    fn()=>"({$e('int')} <=> {$e('int')})",
                    fn()=>"({$e('str')} <=> {$e('str')})",
                    fn()=>"(int) {$e('bool')}",
                    fn()=>"(int) {$e('str')}",
                    fn()=>"-({$e('int')})",
                    fn()=>"{$e('suit')}->rank()",
                    fn()=>"match (true) { {$e('bool')} => {$e('int')}, {$e('bool')} => {$e('int')}, default => {$e('int')} }",
                    fn()=>"match ({$e('int')} % 3) { 0, 1 => {$e('int')}, default => {$e('int')} }",
                    fn()=>"max({$e('int')}, {$e('int')})",
                    fn()=>$box ? "{$box}->n" : (string)$this->int(1,3),
                    fn()=>$box ? "{$box}->total()" : (string)$this->int(1,3),
                    fn()=>$box ? "({$box}->next?->n ?? {$this->int(0,9)})" : (string)$this->int(1,3),
                    fn()=>"(new \\App\\Fz\\Point(y: {$e('int')}, x: {$e('int')}))->x",
                    fn()=>"(fn (int \$p) => \$p + {$e('int')})({$e('int')})",
                    fn()=>$this->rare ? "({$e('int')} |> abs(...))" : "abs({$e('int')})",
                    fn()=>$this->rare ? "({$e('int')} |> (fn (int \$p) => \$p * 2) |> (fn (\$p) => \$p - 1))" : "min({$e('int')}, 4)",
                ])();
            case 'bool':
                if ($leaf) return $this->of(['true','false']);
                return $this->of([
                    fn()=>"({$e('int')} {$this->of(['<','<=','>','>=','===','!==','==','!='])} {$e('int')})",
                    fn()=>"({$e('str')} {$this->of(['===','!==','==','!=','<'])} {$e('str')})",
                    fn()=>"({$e('int')} {$this->of(['==','!=','<'])} {$e('str')})",
                    fn()=>"({$e('list')} {$this->of(['==','===','!='])} {$e('list')})",
                    fn()=>"!{$e('bool')}",
                    fn()=>"({$e('bool')} {$this->of($this->rare ? ['xor','and','or'] : ['&&','||'])} {$e('bool')})",
                    fn()=>"empty({$e('list')})",
                    fn()=>"isset({$this->base('map',$deep)}['{$this->of(['a','b','z'])}'])",
                    fn()=>"in_array({$e('int')}, {$e('list')}, true)",
                    fn()=>"in_array({$e('str')}, {$e('words')})",
                    fn()=>"({$e('?int')} === null)",
                    fn()=>"is_null({$e('?int')})",
                    fn()=>"(bool) {$e($this->of(['int','str','list','?int']))}",
                    fn()=>"({$e('suit')} === {$e('suit')})",
                    fn()=>"str_contains({$e('str')}, {$e('str')})",
                    fn()=>"({$e('bool')} == {$e('str')})",
                ])();
            case 'str':
                if ($leaf) return $this->word();
                return $this->of([
                    fn()=>"({$e('str')} . {$e('str')})",
                    fn()=>"({$e('str')} . {$e('int')})",
                    fn()=>($v=$this->var('int')) ? "\"n={$v}\"" : $this->word(),
                    fn()=>($v=$this->var('int')) ? "\"<{{$v}}>\"" : $this->word(),
                    fn()=>$box ? "\"{{$box}->label()}/{$box}->n\"" : $this->word(),
                    fn()=>"strtoupper({$e('str')})",
                    fn()=>"implode(',', {$e('list')})",
                    fn()=>"implode('-', {$e('words')})",
                    fn()=>"(string) {$e($this->of(['int','bool','float']))}",
                    fn()=>"sprintf('%03d|%s', {$e('int')}, {$e('str')})",
                    fn()=>"json_encode({$e($this->of(['list','map']))})",
                    fn()=>"{$e('suit')}->{$this->of(['value','name','label()'])}",
                    fn()=>"({$e('?str')} ?? {$e('str')})",
                    fn()=>"substr({$e('str')}, {$this->int(-2,2)}, {$this->int(1,3)})",
                    fn()=>"match ({$e('suit')}) { \\App\\Fz\\Suit::Hearts => {$e('str')}, \\App\\Fz\\Suit::Spades, \\App\\Fz\\Suit::Clubs => {$e('str')} }",
                    fn()=>$this->rare ? "({$e('str')} |> strrev(...) |> strtoupper(...))" : "strrev({$e('str')})",
                    fn()=>$box ? "{$box}->tag" : $this->word(),
                    fn()=>$box ? "{$box}->label()" : $this->word(),
                ])();
            case 'float': return $leaf ? $this->of(['0.5','1.0','-2.25','1e3']) : $this->of([fn()=>"({$e('int')} / 4)",fn()=>"({$e('float')} * 2)",fn()=>"({$e('float')} + {$e('int')})",fn()=>"round({$e('float')}, 1)"])();
            case '?int': return $leaf ? $this->of(['null','4']) : $this->of([
                fn()=>"({$e('bool')} ? {$e('int')} : null)",
                fn()=>"({$e('list')}[{$this->int(0,4)}] ?? null)",
                fn()=>"array_find({$e('list')}, fn (\$p) => \$p > {$this->int(0,4)})",
                fn()=>"array_key_last({$e('list')})",
                fn()=>$box ? "{$box}->maybe({$e('bool')})?->n" : 'null',
                fn()=>$box ? "{$box}->next?->add({$e('int')})->n" : 'null',
            ])();
            case '?str': return $leaf ? $this->of(['null',$this->word()]) : "({$e('bool')} ? {$e('str')} : null)";
            case 'list':
                if ($leaf) return '['.implode(', ',array_map(fn()=>(string)$this->int(-2,9),range(1,$this->int(1,4)))).']';
                return $this->of([
                    fn()=>"[{$e('int')}, {$e('int')}]",
                    fn()=>"[...{$e('list')}, {$e('int')}]",
                    fn()=>"[{$e('int')}, ...{$e('list')}, ...{$e('list')}]",
                    fn()=>"array_map(fn (int \$p) => \$p {$this->of(['+','-'])} {$e('int')}, {$e('list')})",
                    fn()=>"array_values(array_filter({$e('list')}, fn (\$p) => \$p {$this->of(['>','<','!=='])} {$e('int')}))",
                    fn()=>"array_filter({$e('list')})",
                    fn()=>"array_reverse({$e('list')})",
                    fn()=>"array_slice({$e('list')}, {$this->int(-2,2)}, {$this->int(1,3)})",
                    fn()=>"array_values({$e('map')})",
                    fn()=>"array_merge({$e('list')}, {$e('list')})",
                    fn()=>"({$e('bool')} ? {$e('list')} : [])",
                    fn()=>"range({$this->int(0,3)}, {$this->int(0,5)})",
                    fn()=>$box ? "{$box}->each(fn (int \$p, int \$q) => \$p * {$this->int(2,3)} + \$q)" : '[7]',
                    fn()=>$box ? "{$box}->items" : '[7]',
                    fn()=>"array_unique({$e('list')})",
                ])();
            case 'words': return $leaf ? "[{$this->word()}, {$this->word()}]" : $this->of([
                fn()=>"[{$e('str')}, {$e('str')}]",
                fn()=>"array_keys({$e('map')})",
                fn()=>"array_map(fn (\$p) => \"p\$p\", {$e('list')})",
                fn()=>"array_map(strval(...), {$e('list')})",
                fn()=>"explode(',', {$e('str')})",
                fn()=>"array_map(fn (\\App\\Fz\\Suit \$p) => \$p->label(), \\App\\Fz\\Suit::cases())",
                fn()=>"array_column(\\App\\Fz\\Suit::cases(), 'name')",
            ])();
            case 'map':
                if ($leaf) return "['a' => {$this->int(0,5)}, '{$this->of(['b','c','d'])}' => {$this->int(0,5)}]";
                return $this->of([
                    fn()=>"['{$this->of(['a','b'])}' => {$e('int')}, ...{$e('map')}]",
                    fn()=>"{$e('map')} + {$e('map')}",
                    fn()=>"array_filter({$e('map')}, fn (\$p, \$q) => \$q !== '{$this->of(['a','b'])}', ARRAY_FILTER_USE_BOTH)",
                    fn()=>"array_map(fn (\$p) => \$p + 1, {$e('map')})",
                    fn()=>"array_merge({$e('map')}, {$e('map')})",
                    fn()=>"compact('zz') + {$e('map')}",
                ])();
            case 'suit': return $leaf ? $this->of(['\\App\\Fz\\Suit::Hearts','\\App\\Fz\\Suit::Spades','\\App\\Fz\\Suit::Wild']) : $this->of([
                fn()=>"\\App\\Fz\\Suit::best({$e('int')})",fn()=>"\\App\\Fz\\Suit::from('{$this->of(['h','s','c'])}')",
                fn()=>"(\\App\\Fz\\Suit::tryFrom({$e('str')}) ?? {$e('suit')})"])();
            case 'box': return $this->of([
                fn()=>"new \\App\\Fz\\Box({$e('int')}, {$e('str')})",fn()=>"new \\App\\Fz\\Box(tag: {$e('str')}, n: {$e('int')})",
                fn()=>"\\App\\Fz\\Box::make({$e('int')}, {$e('str')}, ...{$e('list')})",fn()=>"\\App\\Fz\\Crate::make({$e('int')})",
                fn()=>"\\App\\Fz\\Box::make(...['tag' => {$e('str')}, 'n' => {$e('int')}])"])();
            case 'fn': return "fn (int \$p) => \$p + {$e('int')}";
        }
        throw new LogicException($type);
    }

    // isset() takes no computed value.
    private function base(string $type,int $deep): string { return $this->var($type) ?? '$empty'; }

    // --- Checks -------------------------------------------------------------

    // The recorder leaves its number here. checks() puts the assertion.
    public function check(string $expr, string $type): string
    {
        $n = $this->checks++;
        $kind = $this->log && $this->chance($this->repeats ? 75 : 10) ? 'log' : 'expect';
        if ($type==='box') { $expr .= $this->of(['->n','->label()','->items']); }
        elseif ($type==='suit') $expr .= $this->of(['->name','->label()']);
        elseif ($type==='fn') $expr = "$expr({$this->int(0,4)})";
        $this->kinds[$n] = [$kind,$expr,$type,$this->int(0,1_000_000)];
        if ($this->caught) $this->safe[$n] = true;
        return "/*#$n*/";
    }

    private function checkVar(): string
    {
        $names = array_keys($this->vars);
        if (!$names) return $this->check($this->expr('int'),'int');
        $name = $this->of(array_slice($names,-5));
        return $this->check($name,$this->vars[$name]);
    }

    // --- Statements ---------------------------------------------------------

    /** @return list<string> */
    public function block(int $size): array
    {
        $before = $this->vars;
        $lines = [];
        for ($i=0;$i<$size;++$i) {
            array_push($lines,...$this->statement());
            if ($this->chance(40)) $lines[] = $this->checkVar();
        }
        if ($this->depth>0) $this->vars = $before;
        return $lines;
    }

    private function nested(int $size, bool $repeats=false): array
    {
        [$was,$this->repeats] = [$this->repeats,$this->repeats || $repeats];
        ++$this->depth;
        $lines = $this->block($size);
        --$this->depth;
        $this->repeats = $was;
        return array_map(static fn($line)=>'    '.$line,$lines);
    }

    private function declare(string $type, string $name='', string $value=''): array
    {
        $name = $name ?: $this->fresh();
        $value = $value ?: $this->expr($type,$this->chance(30) ? 0 : 1);
        $this->vars[$name] = $type;
        return ["$name = $value;"];
    }

    /** @return list<string> */
    private function statement(): array
    {
        $flat = ['declare','declare','declare','assign','assign','append','setKey','unset','step','destructure','swap','copy','alias','coalesce','refCall','refCall','valueCallback','slotCapture','objectCall','closure','refClosure','refClosure','staticClosure','callback','generator','hooked','conditionalWrite','chainAssign','throws','spread','higher','each','sequence','nestedArray','interpolate','point','functionRef','listRef','builtinRef','earlyReturn','helperReturn','recursion','staticFn','nestedCoalesce','stringStep','returnInLoop','returnsClosure','callableForm','whileChanging','objectsInList','assignInCondition','assignInCondition','assignInArgs','testState','testState','swapEntries','unhandled','staticState','keyedNested'];
        if ($this->rare) array_push($flat,'refTo','cloneWith','pipe','refTo','cloneWith','pipe');
        $deep = ['if','if','foreach','foreach','foreach','for','while','doWhile','try','try','matchStmt','nestedLoop','boundCallback','tryInLoop','tryInLoop','tryReturn'];
        if ($this->rare) array_push($deep,'switch','foreachRef');
        $pick = $this->depth<3 && $this->chance(38) ? $this->of($deep) : $this->of($flat);
        return $this->{'make'.ucfirst($pick)}();
    }

    private function type(): string { return $this->of(['int','int','int','str','str','bool','list','list','map','words','?int','?str','suit','box','box','float','fn']); }
    private function makeSlotCapture(): array
    {
        $a=$this->fresh();
        $o=$this->fresh();
        $n=$this->int(2,20);
        $setup=["$o = new \\App\\Fz\\Six;","$a = [$n, 1];"];
        $read="{$a}[0]";
        $key="{$a}['y']";
        $capture=$this->of(["fn () => count($a)", "function () use ($a) { return count($a); }",
            "fn () => (fn () => count($a))()", "function () use (&$a) { return count($a); }"]);
        $target=$this->of(["{$o}->run",'\\App\\Fz\\Six::srun']);
        $body=$this->of([
            ["$target($key, $capture);", "expect($key)->toBe(2);"],
            ["expect({$o}->bumpRun($read, fn () => $read))->toBe($n);"],
            ["{$o}->put($key, count($a));", "expect($key)->toBe(2);"],
            ["{$o}->put($read, array_shift($a));", "expect($a)->toBe([$n]);"],
            ["$a = new \\stdClass;", "{$a}->x = $n;", "{$o}->put({$a}->y, count(get_object_vars($a)));", "expect({$a}->y)->toBe(1);"],
            ["$a = [[$n]];", "{$o}->run({$a}[0]['y'], fn () => count({$a}[0]));", "expect({$a}[0]['y'])->toBe(1);"],
            ["expect({$o}->bumpRead($read, $a))->toBe(".($n+1).");"],
        ]);
        return [...$setup,...$body];
    }

    private function makeValueCallback(): array
    {
        $n=$this->fresh();
        $this->vars[$n]='int';
        if ($this->chance(40)) {
            $op=$this->of(["$n++","++$n"]);
            $access=$this->of(['->','?->']);
            $start=$this->int(0,20);
            $second=$op==="$n++" ? $start : $start+1;
            return ["$n = $start;", "expect(collect([new \\App\\Fz\\Svc])->first(){$access}pair($n, $op))->toBe([$start, $second]);"];
        }
        $target=$this->of(['collect([new \App\Fz\Svc])->first()->retry','\App\Fz\Svc::repeat','collect([new \App\Fz\Svc])->first()->magic']);
        $by=$this->int(1,9);
        return ["$n = {$this->int(0,20)};", "$target($n, function () use (&$n) { $n += $by; });", $this->check($n,'int')];
    }

    private function makeDeclare(): array { return $this->declare($this->type()); }
    private function makeAssign(): array
    {
        $type = $this->of(['int','str','bool','list','map','?int','box']);
        $name = $this->var($type,true);
        return $name ? ["$name = {$this->expr($type)};"] : $this->declare($type);
    }
    private function need(string $type, array &$lines): string
    {
        if ($name=$this->var($type,true)) return $name;
        $name = $this->fresh();
        array_push($lines,...$this->declare($type,$name));
        return $name;
    }
    private function makeAppend(): array { $l=[]; $v=$this->need('list',$l); $l[]="{$v}[] = {$this->expr('int')};"; return $l; }
    private function makeSetKey(): array
    {
        $l=[]; $v=$this->need('map',$l); $key=$this->of(["'a'","'b'","'k'"]);
        $l[]=$this->of(["{$v}[$key] = {$this->expr('int')};","{$v}[$key] ??= {$this->expr('int')};","{$v}[$key] = ({$v}[$key] ?? 0) + {$this->expr('int')};"]);
        return $l;
    }
    private function makeUnset(): array { $l=[]; $v=$this->need('map',$l); $l[]="unset({$v}['{$this->of(['a','b','k'])}']);"; return $l; }
    private function makeStep(): array
    {
        $l=[]; $v=$this->need('int',$l);
        return [...$l,...$this->of([["$v++;"],["--$v;"],["$v += {$this->expr('int')};"],["$v -= {$this->expr('int')};"],["$v = $v % 50;"],
            [($n=$this->fresh())." = {$v}++ + $v;",$this->check($n,'int')],[($n=$this->fresh())." = {$v} + ++$v;",$this->check($n,'int')],[($n=$this->fresh())." = [$v, ++$v, {$v}--, $v];",$this->check($n,'list')]])];
    }
    private function makeDestructure(): array
    {
        [$a,$b] = [$this->fresh(),$this->fresh()];
        $l = $this->of([
            fn()=>["[$a, $b] = [{$this->expr('int')}, {$this->expr('int')}];"],
            fn()=>["['x' => $a, 'y' => $b] = ['y' => {$this->expr('int')}, 'x' => {$this->expr('int')}];"],
            fn()=>["[, $a, [$b]] = [1, {$this->expr('int')}, [{$this->expr('int')}]];"],
            fn()=>["list(1 => $a, 0 => $b) = [{$this->expr('int')}, {$this->expr('int')}];"],
        ])();
        $this->vars[$a] = $this->vars[$b] = 'int';
        return $l;
    }
    private function makeSwap(): array { $l=[]; $a=$this->need('int',$l); $b=$this->fresh(); array_push($l,...$this->declare('int',$b)); $l[]="[$a, $b] = [$b, $a];"; return $l; }
    private function makeCopy(): array
    {
        $l=[]; $a=$this->need('list',$l); $b=$this->fresh();
        $this->vars[$b]='list';
        return [...$l,"$b = $a;",$this->of(["{$b}[] = {$this->int(10,19)};","{$a}[] = {$this->int(10,19)};","{$b}[0] = 77;","array_push($a, 5);","sort($b);","array_unshift($a, 1);"]),$this->check($a,'list'),$this->check($b,'list')];
    }
    private function makeAlias(): array
    {
        $l=[]; $a=$this->need('box',$l); $b=$this->fresh(); $how=$this->of(["$b = $a;","$b = clone $a;"]);
        $this->vars[$b]='box';
        return [...$l,$how,$this->of(["{$b}->n = {$this->expr('int')};","{$a}->n++;","{$b}->add({$this->expr('int')});","{$b}->items[] = 8;","{$a}->link($b);"]),$this->check($a,'box'),$this->check($b,'box')];
    }
    private function makeCoalesce(): array { $l=[]; $v=$this->need('?int',$l); $l[]="$v ??= {$this->expr('int')};"; return $l; }
    // What a method writes by reference, on a path that may not run.
    private function makeRefCall(): array
    {
        $l=[]; $box=$this->need('box',$l); $n=$this->need('int',$l); $list=$this->need('list',$l); $r=$this->fresh();
        $call="{$box}->bump($n".$this->of(['',", {$this->int(1,3)}",", by: {$this->int(1,4)}"]).')';
        array_push($l,...$this->of([
            fn()=>["$call;"],
            fn()=>["$r = {$this->expr('bool')} && $call;"],
            fn()=>["$r = {$this->expr('bool')} || $call;"],
            fn()=>["$r = {$this->expr('bool')} ? $call : false;"],
            fn()=>["if ({$this->expr('bool')} && $call) {",...$this->nested(1),'}'],
            fn()=>["if ({$this->expr('bool')}) { $call; }"],
            fn()=>["$r = {$box}->take($list);"],
            fn()=>["while (count($list) > 1 && {$box}->take($list) !== null) {",...$this->nested(1,true),'}'],
            fn()=>["\\App\\Fz\\Box::swap($n, $list);","\\App\\Fz\\Box::swap($n, $list);"],
        ])());
        return [...$l,$this->check($n,'int'),$this->check($list,'list')];
    }
    private function makeObjectCall(): array
    {
        $l=[]; $v=$this->need('box',$l);
        $l[]=$this->rare ? $this->of(["{$v}->n -= {$this->expr('int')};","{$v}->{'n'} = {$this->int(1,9)};"]) : $this->of(["{$v}->add({$this->expr('int')})->add();","{$v}->push(...{$this->expr('list')});","{$v}->link({$this->expr('box')});","{$v}->tag .= {$this->expr('str')};","{$v}->items = {$this->expr('list')};","{$v}->next?->add(2);","{$v}->maybe({$this->expr('bool')})?->push({$this->expr('int')});"]);
        return $l;
    }
    private function makeCloneWith(): array
    {
        $l=[]; $a=$this->need('box',$l); $b=$this->fresh(); $this->vars[$b]='box';
        return [...$l,"$b = clone($a, ['n' => {$this->expr('int')}]);",$this->check($a,'box'),$this->check($b,'box')];
    }
    private function makePoint(): array
    {
        $p=$this->fresh('p'); $q=$this->fresh('p');
        return ["$p = new \\App\\Fz\\Point({$this->expr('int')}, y: {$this->expr('int')});","$q = {$p}->moved(dy: {$this->expr('int')})->withX({$this->expr('int')});",
            $this->check("[{$p}->x, {$q}->x, {$q}->y, {$q}->from?->y, {$q}->from?->from?->x]",'array'),
            ...($this->chance(30) ? ["try { {$p}->x = 1; } catch (\\Error \$e) { \$log[] = \$e->getMessage(); }"] : [])];
    }
    private function inClosure(callable $fn, bool $log, array $vars): array
    {
        $was=[$this->vars,$this->fixed,$this->log,$this->repeats]; [$this->vars,$this->log,$this->repeats]=[$vars,$log,true];
        ++$this->depth; $lines=$fn(); --$this->depth;
        [$this->vars,$this->fixed,$this->log,$this->repeats]=$was;
        return $lines;
    }
    private function makeClosure(): array
    {
        $l=[]; $n=$this->need('int',$l); $f=$this->fresh('f'); $r=$this->fresh(); $x=$this->fresh('x');
        $body=$this->inClosure(fn()=>[...$this->nested($this->int(1,2)),"    return {$this->expr('int')};"],false,[$x=>'int',$n=>'int']);
        $l=[...$l,"$f = function (int $x) use ($n) {",...$body,'};',...($this->chance(50) ? ["$n = {$this->expr('int')};"] : []),"$r = $f({$this->expr('int')}) + $f({$this->int(0,3)});",$this->check($r,'int'),$this->check($n,'int')];
        $this->vars[$r]='int';
        return $l;
    }
    private function makeRefClosure(): array
    {
        $l=[]; $n=$this->need('int',$l); $list=$this->need('list',$l); $f=$this->fresh('f'); $x=$this->fresh('x');
        $body=$this->inClosure(fn()=>$this->nested($this->int(1,2)),true,[$x=>'int',$n=>'int',$list=>'list']);
        $l=[...$l,"$f = function (int $x = 1) use (&$n, &$list, &\$log) {",...$body,"    $n += $x;","    {$list}[] = $n;",...($this->chance(50)?["    return $n;"]:[]),'};'];
        array_push($l,...$this->of([
            fn()=>["$f(2);"],
            fn()=>["$f(2);","$n = {$this->expr('int')};","$f();"],
            fn()=>["if ({$this->expr('bool')}) { $f({$this->int(1,4)}); }"],
            fn()=>["foreach ([1, 2] as \$i) { $f(\$i); }"],
            fn()=>["array_map($f, [1, 2]);"],
            fn()=>["(new \\App\\Fz\\Box)->call($f, 3);"],
        ])());
        return [...$l,$this->check($n,'int'),$this->check($list,'list')];
    }
    private function makeStaticClosure(): array
    {
        $f=$this->fresh('f');
        return ["$f = function (int \$by = 1) { static \$calls = 0; \$calls += \$by; return \$calls; };","$f();","$f({$this->expr('int')});",$this->check("$f()",'int')];
    }
    private function makeCallback(): array
    {
        $l=[]; $box=$this->need('box',$l); $t=$this->fresh(); $l[]="$t = 0;"; $this->vars[$t]='int'; $l[]="{$box}->push(1, 2, 3);";
        $l[]=$this->of($this->rare ? ["array_walk({$box}->items, function (\$x, \$i) use (&$t) { $t += \$x * \$i; });","usort({$box}->items, fn (\$a, \$b) => \$b <=> \$a);"] : ["{$box}->each(function (\$x) use (&$t) { $t += \$x; });",
            "$t = array_reduce({$box}->items, fn (\$c, \$x) => \$c + \$x, {$this->int(0,3)});","$t = {$box}->call(fn (int ...\$xs) => count(\$xs), 1, 2);",
            "$t = {$box}->call({$box}->total(...));","$t = {$box}->call([{$box}, 'total']);"]);
        return [...$l,$this->check($t,'int'),$this->check($box,'box')];
    }
    private function makeGenerator(): array
    {
        $g=$this->fresh('g'); $o=$this->fresh(); $this->vars[$o]='array'; $n=$this->expr('int');
        return $this->of($this->rare ? [
            fn()=>["$g = (function () { foreach ([1, 2, 3] as \$x) { if (\$x === 2) continue; yield \"k\$x\" => \$x * 2; } return 9; })();","$o = iterator_to_array($g);","{$o}['r'] = {$g}->getReturn();"],
            fn()=>["$g = function (int \$m) { yield from [\$m, \$m + 1]; yield \$m * 2; };","$o = [...$g({$this->int(1,4)})];"],
        ] : [
            fn()=>["$o = [];","foreach ((new \\App\\Fz\\Box($n))->count(4) as \$k => \$x) {","    if (\$k === 'k{$this->int(0,3)}') {$this->of(['continue','break'])};","    {$o}[\$k] = \$x;",'}'],
            fn()=>["$g = (new \\App\\Fz\\Box($n))->count(3);","$o = [{$g}->current()];","{$o}[] = {$g}->send({$this->int(1,4)});","{$o}[] = {$g}->key();"],
        ])();
    }
    private function makeHooked(): array
    {
        $t=$this->fresh('t');
        return ["$t = new \\App\\Fz\\Temp({$this->expr('int')});",$this->of(["{$t}->f = {$this->expr('int')};","{$t}->name = 'warm';","{$t}->c++;",$this->rare ? "{$t}->f += 4;" : "{$t}->c = 3;"]),$this->check("[{$t}->f, {$t}->f, {$t}->reads, {$t}->name, {$t}->c]",'array')];
    }
    private function makeRefTo(): array
    {
        $l=[]; $a=$this->need('list',$l); $n=$this->need('int',$l); $r=$this->fresh('r');
        return [...$l,...$this->of([["$r = &$n;","$r += 5;"],["$r = &{$a}[0];","$r = 41;","unset($r);"],["$r = &$a;","{$r}[] = 6;"]]),$this->check($n,'int'),$this->check($a,'list')];
    }
    private function makeListRef(): array
    {
        $a=$this->fresh(); $this->vars[$a]='array';
        return ["$a = [[1, 2], [3, 4]];","foreach ($a as [\$l, \$m]) { \$log[] = \$l * \$m; }","foreach ($a as \$i => \$pair) { {$a}[\$i][] = array_sum(\$pair); }"];
    }
    private function makeConditionalWrite(): array { $l=[]; $v=$this->need('int',$l); $r=$this->fresh(); $l[]=$this->of(["$r = {$this->expr('bool')} && ($v = {$this->expr('int')}) > 2;","$r = {$this->expr('bool')} ? $v++ : --$v;","$r = ($v = {$this->expr('int')}) + $v;","$r = {$this->expr('bool')} || $v++;","$r = {$this->expr('?int')} ?? $v++;"]); return [...$l,$this->check($r,'any'),$this->check($v,'int')]; }
    private function makeChainAssign(): array { [$a,$b]=[$this->fresh(),$this->fresh()]; $type=$this->of(['int','list','box']); $l=["$a = $b = {$this->expr($type)};"]; $this->vars[$a]=$this->vars[$b]=$type; return $l; }
    private function makeThrows(): array
    {
        $box=$this->var('box') ?? '(new \\App\\Fz\\Box(2))';
        $n=$this->checks++; $this->kinds[$n]=['raw','','throws',$this->int(0,1_000_000),$this->of([
            ["expect(fn () => {$box}->fail('no'))->toThrow(\\App\\Fz\\Oops::class);","expect(fn () => {$box}->fail('no'))->toThrow(\\InvalidArgumentException::class);"],
            ["expect(fn () => {$box}->fail('no way'))->toThrow('no');","expect(fn () => {$box}->fail('no way'))->toThrow('yes');"],
            ["expect(fn () => {$box}->check(9))->toThrow(\\App\\Fz\\Oops::class, 'too big: 9');","expect(fn () => {$box}->check(3))->toThrow(\\App\\Fz\\Oops::class);"],
            ["expect(fn () => {$box}->check(4))->not->toThrow(\\App\\Fz\\Oops::class);","expect(fn () => {$box}->check(6))->not->toThrow(\\App\\Fz\\Oops::class);"],
            // The recorder does not run the closure, so what it writes must stay in it.
            ["expect(function () use ($box) { \$b = clone $box; \$b->add(1); throw new \\LogicException('x'); })->toThrow(\\LogicException::class);","expect(function () use ($box) { \$b = clone $box; \$b->add(1); })->toThrow(\\LogicException::class);"],
        ])];
        if (!str_starts_with($box,'$')) $this->kinds[$n][4]=["expect(fn () => {$box}->fail('no'))->toThrow(\\App\\Fz\\Oops::class);","expect(fn () => {$box}->check(1))->toThrow(\\App\\Fz\\Oops::class);"];
        if ($this->caught) $this->safe[$n]=true;
        return ["/*#$n*/"];
    }
    private function makeSpread(): array { $f=$this->fresh('f'); $args="...{$this->expr('list')}"; return ["$f = fn (int \$a, int \$b = 7, int ...\$rest) => [\$a, \$b, \$rest];",$this->check($this->of(["$f(1, $args)","$f(b: {$this->int(1,4)}, a: {$this->expr('int')})","$f(...['b' => 2, 'a' => {$this->expr('int')}])"]),'array')]; }
    private function makeNestedArray(): array { $a=$this->fresh(); $this->vars[$a]='array'; return ["$a = ['x' => ['y' => {$this->expr('int')}], 'l' => {$this->expr('list')}];",$this->of(["{$a}['x']['z'][] = {$this->expr('int')};","{$a}['l'][] = {$this->expr('int')};","unset({$a}['x']['y']);","{$a}['x']['y'] += {$this->expr('int')};","{$a}['new']['deep'] = {$this->expr('str')};","['x' => ['y' => \$got]] = $a; {$a}['got'] = \$got;"])]; }
    private function makeInterpolate(): array { $l=[]; $m=$this->need('map',$l); $l[]="{$m}['a'] = {$this->int(1,9)};"; $n=$this->fresh(); $this->vars[$n]='str'; $box=$this->need('box',$l); return [...$l,"$n = \"{$m}[a] {{$m}['a']} {$box}->n {{$box}->label()}\";"]; }
    private function makePipe(): array { $n=$this->fresh(); $this->vars[$n]='int'; return ["$n = {$this->expr('list')} |> array_values(...) |> (fn (array \$xs) => array_map(fn (\$x) => \$x * 2, \$xs)) |> array_sum(...);"]; }
    private function makeFunctionRef(): array { $l=[]; $n=$this->need('int',$l); $a=$this->need('list',$l); $id=$this->id; return [...$l,$this->of(["fz_bump($n);","if (fz_bump($n) > {$this->int(0,4)}) { \$log[] = $n; }","\$log[] = {$this->expr('bool')} ? fz_bump($n, 2) : $n;","fz_push($a, {$this->expr('int')});","\$log[] = fz_push($a, 1, 2) + count($a);"]),$this->check($n,'int'),$this->check($a,'list')]; }
    // Expectations that go over what they have.
    private function raw(string $right, string $wrong): array { $n=$this->checks++; $this->kinds[$n]=['raw','','raw',0,[$right,$wrong]]; if ($this->caught) $this->safe[$n]=true; return ["/*#$n*/"]; }
    private function makeHigher(): array
    {
        $b=$this->fresh(); $n=$this->int(1,9); $this->vars[$b]='box'; $m=$n+1;
        return ["$b = \\App\\Fz\\Box::make($n, 'hi', 1, 2);",...$this->of([
            fn()=>$this->raw("expect($b)->n->toBe($n)->tag->toBe('hi')->n->toBe($n);","expect($b)->n->toBe($n)->tag->toBe('hi')->n->toBe($m);"),
            fn()=>$this->raw("expect($b)->toBeInstanceOf(\\App\\Fz\\Box::class)->items->toHaveCount(2)->each->toBeInt();","expect($b)->toBeInstanceOf(\\App\\Fz\\Box::class)->items->toHaveCount(2)->each->toBeGreaterThan(1);"),
            fn()=>$this->raw("expect($b)->n->not->toBe($m)->toBe($n);","expect($b)->n->not->toBe($n);"),
            fn()=>$this->raw("expect($b)->next->toBeNull()->and({$b}->n)->toBe($n);","expect($b)->next->not->toBeNull()->and({$b}->n)->toBe($n);"),
            fn()=>$this->raw("expect({$b}->total())->toBe($n + 3);","expect({$b}->total())->toBe($n);"),
            fn()=>$this->raw("expect({$b}->items)->toBe([1, 2])->when({$b}->n > 0, fn (\$e) => \$e->toHaveCount(2))->unless(true, fn (\$e) => \$e->toHaveCount(3));","expect({$b}->items)->toBe([1, 2])->when({$b}->n > 0, fn (\$e) => \$e->toHaveCount(3));"),
            fn()=>$this->raw("expect($b)->toHaveProperty('n', $n)->toHaveProperties(['tag']);","expect($b)->toHaveProperty('n', $m);"),
        ])()];
    }
    private function makeEach(): array
    {
        $a=$this->fresh(); $x=$this->int(2,6); $this->vars[$a]='list'; $y=$x+1;
        return ["$a = [$x, $y];",...$this->of([
            fn()=>$this->raw("expect($a)->each->toBeGreaterThan(1);","expect($a)->each->toBeGreaterThan($x);"),
            fn()=>$this->raw("expect($a)->each(fn (\$e) => \$e->toBeInt()->not->toBe(0));","expect($a)->each(fn (\$e) => \$e->toBeInt()->not->toBe($y));"),
            fn()=>$this->raw("expect($a)->each->not->toBe(1);","expect($a)->each->not->toBe($y);"),
            fn()=>!$this->rare ? $this->raw("expect($a)->each->toBeInt();","expect($a)->each->toBeString();") : $this->raw("expect($a)->each(fn (\$e, \$k) => \$e->toBe(\$k + $x));","expect($a)->each(fn (\$e, \$k) => \$e->toBe(\$k + 1));"),
        ])()];
    }
    private function makeSequence(): array
    {
        $a=$this->fresh(); $x=$this->int(2,6); $this->vars[$a]='list'; $y=$x+1;
        return ["$a = [$x, $y];",...$this->of([
            fn()=>$this->raw("expect($a)->sequence($x, $y);","expect($a)->sequence($x, $x);"),
            fn()=>$this->raw("expect($a)->sequence(fn (\$e) => \$e->toBe($x), fn (\$e) => \$e->toBeGreaterThan($x));","expect($a)->sequence(fn (\$e) => \$e->toBe($x), fn (\$e) => \$e->toBe($x));"),
            fn()=>$this->raw("expect([...$a, ...$a])->sequence(fn (\$e, \$k) => \$e->toBe($x), $y);","expect([...$a, 1])->sequence(fn (\$e, \$k) => \$e->toBe($x), $y);"),
            fn()=>$this->raw("expect($a)->toContain($x)->not->toContain(99)->toEqualCanonicalizing([$y, $x]);","expect($a)->toContain($x)->not->toContain($y);"),
        ])()];
    }

    private function jump(): array
    {
        $what=$this->of($this->loops>1 && $this->rare ? ['break;','continue;','break 2;','continue 2;'] : ['break;','continue;']);
        return ["    if ({$this->expr('bool',1)}) $what"];
    }
    private function loop(string $head, array $first=[], array $last=[], ?array $vars=null, string $end='}'): array
    {
        $was=$this->vars; $fixed=$this->fixed;
        foreach ($vars ?? [] as $name=>$type) { $this->vars[$name]=$type; $this->fixed[$name]=true; }
        ++$this->loops;
        $jump=fn()=>$this->chance(35) ? $this->jump() : [];
        $lines=[$head,...$first,...$jump(),...$this->nested($this->int(1,2),true),...$jump(),...$this->nested(1,true),...$last,$end];
        --$this->loops;
        [$this->vars,$this->fixed]=[$was,$fixed];
        return $lines;
    }
    private function makeIf(): array
    {
        $l=["if ({$this->expr('bool')}) {",...$this->nested($this->int(1,3))];
        if ($this->chance(30)) $l=[...$l,"} elseif ({$this->expr('bool')}) {",...$this->nested(1)];
        if ($this->chance(50)) $l=[...$l,'} else {',...$this->nested($this->int(1,2))];
        return [...$l,'}'];
    }
    private function makeForeach(): array
    {
        [$k,$v]=[$this->fresh('k'),$this->fresh('e')];
        return $this->of([
            fn()=>$this->loop("foreach ({$this->expr('list')} as $v) {",vars:[$v=>'int']),
            fn()=>$this->loop("foreach ({$this->expr('list')} as $k => $v) {",vars:[$k=>'int',$v=>'int']),
            fn()=>$this->loop("foreach ({$this->expr('map')} as $k => $v) {",vars:[$k=>'str',$v=>'int']),
            fn()=>$this->loop("foreach (\\App\\Fz\\Suit::cases() as $v) {",vars:[$v=>'suit']),
            fn()=>$this->loop("foreach ([[1, 'a'], [{$this->expr('int')}, 'b']] as [$v, $k]) {",vars:[$k=>'str',$v=>'int']),
        ])();
    }
    private function makeForeachRef(): array { $l=[]; $a=$this->need('list',$l); $v=$this->fresh('e'); return [...$l,"foreach ($a as &$v) {","    if ($v > {$this->int(1,6)}) {$this->of(['continue','break'])};","    $v = $v * 2 + {$this->expr('int')};",'}',"unset($v);",$this->check($a,'list')]; }
    private function makeFor(): array { $i=$this->fresh('i'); return $this->loop("for ($i = {$this->int(0,1)}; $i < {$this->int(1,4)}; {$this->of(["$i++","++$i","$i += 2"])}) {",vars:[$i=>'int']); }
    private function makeWhile(): array { $i=$this->fresh('i'); return ["$i = 0;",...$this->loop("while ($i < {$this->int(1,4)}) {",["    $i++;"],[],[$i=>'int']),$this->check($i,'int')]; }
    private function makeDoWhile(): array { $i=$this->fresh('i'); return ["$i = 0;",...$this->loop('do {',[],[],[$i=>'int'],"} while (++$i < {$this->int(0,3)});"),$this->check($i,'int')]; }
    // A jump that leaves a try, a catch or a loop with a finally on its way.
    private function makeTryInLoop(): array
    {
        $i=$this->fresh('i'); $box=$this->var('box') ?? '(new \\App\\Fz\\Box(2))'; $log=$this->log ? '$log[] = ' : '';
        [$was,$this->caught]=[$this->caught,true];
        ++$this->loops; $this->vars[$i]='int'; $this->fixed[$i]=true;
        $jump=fn()=>$this->chance(40) ? array_map(static fn($x)=>"    $x",$this->jump()) : [];
        $lines=["for ($i = 0; $i < 3; $i++) {",'    try {',...$jump(),...array_map(static fn($x)=>"    $x",$this->nested(1,true)),"        {$log}{$box}->check($i * {$this->int(1,4)});",...$jump(),
            '    } catch (\\App\\Fz\\Oops $e) {',...($this->log ? ['        $log[] = "caught $'.substr($i,1).'";'] : []),...$jump(),...array_map(static fn($x)=>"    $x",$this->nested(1,true))];
        if ($this->chance(35)) { [$loops,$this->loops]=[$this->loops,0]; $lines=[...$lines,'    } finally {',...array_map(static fn($x)=>"    $x",$this->nested(1,true))]; $this->loops=$loops; }
        $lines=[...$lines,'    }',...$this->nested(1,true),'}'];
        --$this->loops; $this->caught=$was; unset($this->vars[$i],$this->fixed[$i]);
        return $lines;
    }
    private function makeTryReturn(): array
    {
        $f=$this->fresh('f'); $x=$this->fresh('x'); $r=$this->fresh(); $n='$this_'; $l=[]; $n=$this->need('int',$l); $throw=$this->int(1,4);
        $body=$this->inClosure(fn()=>[...$this->nested(1),"    try {","        if ($x > $throw) throw new \\LogicException('big');","        return $x + $n;","    } catch (\\LogicException \$e) {",
            $this->chance(50) ? "        return strlen(\$e->getMessage());" : "        $n = 40;",...($this->chance(40) ? ['    } finally {',"        $n++;"] : []),'    }',"    return $n;"],false,[$x=>'int',$n=>'int']);
        $l=[...$l,"$f = function (int $x) use ($n) {",...$body,'};',"$r = [$f(1), $f(3), $f(9)];",$this->check($r,'array'),$this->check($n,'int')];
        return $l;
    }
    private function makeEarlyReturn(): array
    {
        $f=$this->fresh('f'); $x=$this->fresh('x'); $l=[]; $n=$this->need('int',$l); $r=$this->fresh(); $this->vars[$r]='str';
        $body=$this->inClosure(fn()=>["    if ({$this->expr('bool')}) return 'a';",...$this->nested(1),"    if ($x > {$this->int(0,3)}) { $n++; return \"b$n\"; }",...$this->nested(1),"    return $x === 0 ? 'zero' : (string) $n;"],false,[$x=>'int',$n=>'int']);
        return [...$l,"$f = function (int $x) use (".$this->of(['','&'])."$n): string {",...$body,'};',"$r = $f(0) . $f(2) . $f({$this->expr('int')});",$this->check($r,'str'),$this->check($n,'int')];
    }
    private function makeReturnInLoop(): array
    {
        $f=$this->fresh('f'); $x=$this->fresh('x'); $r=$this->fresh();
        $body=$this->of([["    foreach ([3, 5, 8] as \$i => \$y) {","        if (\$y > $x) return \$i;",'    }','    return null;'],["    foreach ([3, 5, 8] as \$y) {","        foreach ([1, 2] as \$z) {","            if (\$y * \$z > $x) return [\$y, \$z];",'        }','    }','    return [];'],
            ["    \$n = 0;","    while (true) {","        \$n += 2;","        if (\$n > $x) return \$n;",'    }'],["    for (\$i = 0; \$i < 5; \$i++) {","        if (\$i === 1) continue;","        if (\$i * 2 >= $x) return \$i;",'    }',"    return -1;"]]);
        return ["$f = function (int $x) {",...$body,'};',"$r = [$f(0), $f(4), $f(30 % 17)];",$this->check($r,'array')];
    }
    private function makeHelperReturn(): array { $r=$this->fresh(); $this->vars[$r]='int'; return ["$r = fz_find({$this->expr('list')}, {$this->expr('int')}) ?? {$this->int(20,29)};",$this->check($r,'int')]; }
    private function makeRecursion(): array { $f=$this->fresh('f'); $r=$this->fresh(); $this->vars[$r]='int'; return ["$f = function (int \$n) use (&$f): int { return \$n < 2 ? 1 : \$n * $f(\$n - 1) % 91; };","$r = $f({$this->int(1,6)}) + fz_fib({$this->int(1,7)});",$this->check($r,'int')]; }
    private function makeStaticFn(): array { $l=[]; $n=$this->need('int',$l); $f=$this->fresh('f'); $r=$this->fresh(); $this->vars[$r]='list'; return [...$l,"$f = static fn (int ...\$xs): array => [...\$xs, $n];","$n = {$this->expr('int')};","$r = $f(...{$this->expr('list')});",$this->check($r,'list')]; }
    private function makeNestedCoalesce(): array
    {
        $a=$this->fresh(); $r=$this->fresh(); $l=[]; $box=$this->need('box',$l);
        return [...$l,"$a = ['p' => ['q' => {$this->expr('?int')}], 's' => null];",$this->of(["$r = {$a}['p']['q'] ?? {$a}['s']['t'] ?? 'none';","$r = [isset({$a}['p']['q']), isset({$a}['s']), isset({$a}['z']['q']), empty({$a}['p']['q'])];","{$a}['s'] ??= 5; {$a}['p']['z'] ??= {$this->expr('int')}; $r = $a;",
            "$r = {$box}->next?->next?->n ?? {$box}->next?->label() ?? 'last';","$r = [isset({$box}->next), isset({$box}->next->n), isset({$box}->items[1]), {$box}->items[1] ?? 'no'];","{$box}->next ??= new \\App\\Fz\\Box(4); $r = {$box}->next->n;"]),$this->check($r,'any')];
    }
    private function makeStringStep(): array { $s=$this->fresh(); $r=$this->fresh(); return ["$s = {$this->expr('str')};",$this->of(["$r = $s . 1 . 2.0 . true . null;","$r = [$s == 0, $s == '0', $s == null, $s == false, '1' + 1, '1.5' + 1, 7 <=> '7'];","{$s} .= {$this->expr('int')} + 1; $r = $s;","$r = [10 % 3, -10 % 3, 7 / 2, 6 / 2, 2 ** 3, 2 ** -1, 1.0, 0.1 + 0.2, 1e3];","$r = [(int) '12abc', (float) '1.50', (string) 0.1, (string) 1e25, (bool) '0', (array) 'x', 010, 0x1f, 1_000];","$r = [[1, 2] <=> [1, 3], [1, 2] == [2 => 1], 'abc' < 'abd', [] == false, null <=> false, '10' == '1e1', 'a' == 0];","$r = {$s}[0] ?? 'none';"]),$this->check($r,'any')]; }
    private function makeReturnsClosure(): array { [$f,$g]=[$this->fresh('f'),$this->fresh('f')]; $r=$this->fresh(); $l=[]; $n=$this->need('int',$l); return [...$l,...$this->of([["$f = fn (int \$a) => fn (int \$b) => \$a * \$b + $n;","$g = $f({$this->int(1,4)});","$n++;"],["$f = function (int \$a) use (&$n) { return function (int \$b) use (\$a, &$n) { return $n += \$a + \$b; }; };","$g = $f({$this->int(1,4)});","$n = {$this->expr('int')};"],["$f = function (int \$a) use ($n) { \$a++; return fn (int \$b) => [\$a, \$b, $n]; };","$g = $f($n);","$n = 0;"]]),"$r = [$g(1), $g(2)];",$this->check($r,'array'),$this->check($n,'int')]; }
    private function makeCallableForm(): array { $r=$this->fresh(); $l=[]; $box=$this->need('box',$l); return [...$l,"$r = ".$this->of(["array_map('strtoupper', {$this->expr('words')})","array_map([{$box}, 'check'], [1, 2])","array_map({$box}->check(...), [0, 5])","[{$box}, 'label']()","array_map(null, [1, 2], ['a', 'b'])","array_map(fn (\$x, \$y) => \$x . \$y, [1, 2], ['a', 'b'])","call_user_func([{$box}, 'total'])","call_user_func_array(fn (...\$z) => \$z, ['a' => 1, 'b' => 2])","array_sum(array_map(intval(...), {$this->expr('words')}))","array_filter([1, null, 0, 'a', '', []])","array_map(\\App\\Fz\\Suit::best(...), [0, 1])[1]->name","is_callable([{$box}, 'nope'])","array_reduce({$this->expr('list')}, function (\$c, \$x) { \$c[] = \$x; return \$c; }, [])"]).';',$this->check($r,'any')]; }
    // foreach goes over the array that it had at the start.
    private function makeWhileChanging(): array { $l=[]; $a=$this->need('list',$l); $c=$this->fresh(); $m=$this->fresh(); return [...$l,...$this->of([["$c = 0;","foreach ($a as \$x) { if ($c < 9) {$a}[] = \$x + 1; $c++; }",$this->check($c,'int')],["$m = ['a' => 1, 'b' => 2, 'c' => 3];","foreach ($m as \$k => \$x) { unset({$m}['b']); {$m}[\$k . 'x'] = \$x; }",$this->check($m,'map')],["$m = 3;","foreach ({$a} as $m) { $a = [$m]; }",$this->check($m,'int')],["$c = count($a);","foreach ($a as \$k => \$x) { {$a}[\$k] = \$x * $c; $c--; }",$this->check($c,'int')]]),$this->check($a,'list')]; }
    private function makeObjectsInList(): array { $o=$this->fresh(); $l=[]; $box=$this->need('box',$l); return [...$l,"$o = [{$box}, new \\App\\Fz\\Box({$this->expr('int')}), 'k' => clone {$box}];",$this->of(["foreach ($o as \$x) { \$x->n += 2; }","{$o}[1]->n = {$this->expr('int')};","{$o}['k']->items[] = 5; {$o}[0]->tag = 'zero';","foreach ($o as \$k => \$x) { if (\$k === 'k') \$x->link({$o}[0]); else \$x->n--; }","array_map(fn (\$x) => \$x->add(1), $o);","usort($o, fn (\$x, \$y) => \$x->n <=> \$y->n);"]),$this->check("array_map(fn (\$x) => [\$x->n, \$x->tag, \$x->items, \$x->next?->tag], $o)",'array'),$this->check($box,'box')]; }
    private function makeAssignInCondition(): array { $x=$this->fresh(); $l=[]; $a=$this->need('list',$l); $n=$this->need('int',$l); $this->vars[$x]='any'; return [...$l,...$this->of([["if (($x = {$this->expr('int')}) > 3) {",...$this->nested(1),'} else {',"    $x = 7;",'}'],["if ($x = {$this->expr('list')}) {",...$this->nested(1),'}'],["if (!$x = {$this->expr('?int')}) {",...$this->nested(1),'}'],["if ({$this->expr('bool')} && ($x = {$this->expr('int')}) !== 2) {",...$this->nested(1),"    $n = $x;",'} else {',"    $x = 1;",'}'],
        ["$x = 0;","while (($x = $x + 2) < 7) {",...$this->nested(1,true),'}'],["if (($x = {$this->expr('int')}) && $x > 2 || ($x = 5)) {",...$this->nested(1),'}'],["if ({$this->expr('bool')}) {",...$this->nested(1),"    $x = 3;","} elseif (($x = {$this->expr('int')}) > 1) {",...$this->nested(1),'} else {',"    $x += 10;",'}'],["$x = $n;","$n = ($x === 3 ? $x = 4 : $x++) + $x;"]]),$this->check($x,'any'),$this->check($n,'int')]; }
    private function makeAssignInArgs(): array { $x=$this->fresh(); $r=$this->fresh(); $this->vars[$x]='int'; return ["$x = {$this->expr('int')};","$r = ".$this->of(["max($x = 3, $x + 1)","[$x, $x = 5, $x]","[$x => $x++, 'z' => $x]","sprintf('%d-%d', $x++, $x)","new \\App\\Fz\\Point($x++, $x)->y","(function (...\$z) { return \$z; })($x, ++$x, $x -= 2)","\"a{$x}\" . ++$x . \"b{$x}\"","($x = 2) + ($x = 3) * $x","$x === ($x = 9) || $x === 9"]).';',$this->check($r,'any'),$this->check($x,'int')]; }
    private function makeTestState(): array { if (!$this->log) return $this->makeDeclare(); return [...$this->of([["\$this->n = {$this->expr('int')};","\$this->n++;"],["\$this->list = {$this->expr('list')};","\$this->list[] = {$this->expr('int')};","\$this->n = count(\$this->list);"],["\$this->box = {$this->expr('box')};","\$this->box->add(2);","\$this->n = \$this->box->n;"],["\$this->n = 1;","\$f_ = function () { \$this->n += 4; };","\$f_();"],["\$this->n = {$this->expr('int')};","if ({$this->expr('bool')}) \$this->n = \$this->n * 2;"],["\$this->map = {$this->expr('map')};","\$this->map['a'] ??= 8;","\$this->map['q'] = 1;","\$this->n = \$this->map;"]]),$this->check('$this->n','any')]; }
    private function makeSwapEntries(): array { $a=$this->fresh(); $this->vars[$a]='list'; return ["$a = [4, 5, 6];",$this->of(["[{$a}[0], {$a}[2]] = [{$a}[2], {$a}[0]];","[{$a}[0], {$a}[1]] = [{$a}[1], {$a}[0]];","{$a}[1] = {$a}[0]++ + {$a}[0];","{$a}[{$a}[0] - 4] = 9;","{$a}[] = {$a}[1] = 8;","{$a} = [...array_slice($a, 1), {$a}[0]];"]),$this->check($a,'list')]; }
    private function makeUnhandled(): array { if (!$this->log) return $this->makeDeclare(); $x=$this->expr('int'); return ["try { \$log[] = match ($x) { 1, 2 => 'low', 5 => 'five' }; } catch (\\UnhandledMatchError \$e) { \$log[] = \$e->getMessage(); }"]; }
    private function makeStaticState(): array { $r=$this->fresh(); return ["\\App\\Fz\\Box::\$made = {$this->int(0,3)};","$r = \\App\\Fz\\Box::make(1)->n + \\App\\Fz\\Box::\$made;",$this->check($r,'int'),$this->check('\\App\\Fz\\Box::$made','int')]; }
    private function makeKeyedNested(): array { [$a,$b,$c]=[$this->fresh(),$this->fresh(),$this->fresh()]; $this->vars[$a]=$this->vars[$b]=$this->vars[$c]='int'; return $this->of([["['p' => ['q' => $a, 'r' => $b], 's' => [, $c]] = ['s' => [1, {$this->expr('int')}], 'p' => ['r' => 2, 'q' => 3]];"],["foreach ([['i' => 1, 't' => [2, 3]], ['i' => 4, 't' => [5, 6]]] as ['i' => $a, 't' => [$b, $c]]) { }"],["[$a, $b, $c] = [...[1, 2], {$this->expr('int')}];"]])+[9=>$this->check("[$a, $b, $c]",'array')]; }
    private function makeBuiltinRef(): array
    {
        $l=[]; $a=$this->need('list',$l); $r=$this->fresh();
        return [...$l,...$this->of([["$r = {$this->expr('bool')} && array_shift($a);"],["$r = {$this->expr('bool')} ? array_pop($a) : null;"],["if ({$this->expr('bool')} && array_push($a, 6) > 2) {",...$this->nested(1),'}',"$r = 0;"],["while ((\$y = array_shift($a)) !== null) {",...$this->nested(1,true),'}',"$r = \$y;"],
            ["$r = {$this->expr('?int')} ?? array_pop($a);"],["if ({$this->expr('bool')}) sort($a);","$r = array_unshift($a, 3);"],["$r = array_splice($a, 1, 1);"],["$r = {$this->expr('bool')} || preg_match('/(\\d)(\\d)?/', 'a42', \$m);","$r = \$m[0] ?? 'unset';"],["$r = [array_shift($a), array_pop($a), count($a)];"],["$r = end($a);"]]),$this->check($r,'any'),$this->check($a,'list')];
    }
    private function makeNestedLoop(): array { $i=$this->fresh('i'); ++$this->loops; $was=[$this->vars,$this->fixed]; $this->vars[$i]='int'; $this->fixed[$i]=true; $body=array_map(fn($x)=>"    $x",$this->makeForeach()); [$this->vars,$this->fixed]=$was; --$this->loops; return ["for ($i = 0; $i < 3; $i++) {",...$body,...$this->nested(1,true),'}']; }
    private function makeSwitch(): array
    {
        ++$this->loops; $l=["switch ({$this->expr('int')} % 3) {",'    case 0:',...$this->nested(1),...($this->chance(60)?['        break;']:[]),'    case 1:','    case -1:',...$this->nested(1),...($this->chance(60)?['        break;']:[]),'    default:',...$this->nested(1),'}'];
        --$this->loops; return $l;
    }
    private function makeMatchStmt(): array { $r=$this->fresh(); $l=["$r = match (true) {","    {$this->expr('bool')} => {$this->expr('str')},","    {$this->expr('bool')}, {$this->expr('bool')} => {$this->expr('str')},","    default => {$this->expr('str')},",'};']; $this->vars[$r]='str'; return $l; }
    private function makeTry(): array
    {
        $box=$this->var('box') ?? '(new \\App\\Fz\\Box(2))';
        $throw=$this->of(["{$box}->fail('t');","if ({$this->expr('bool')}) throw new \\LogicException('l');","\$log[] = {$box}->check({$this->expr('int')});","throw new \\App\\Fz\\Oops('o', 3);",'$log[] = intdiv(1, 0);']);
        if (!$this->log) $throw=preg_replace('~^\$log\[\] = ~','',$throw);
        $write=$this->var('int',true); $seen=$this->log ? '$log[] = $e->getMessage();' : '';
        [$was,$this->caught]=[$this->caught,true];
        $l=['try {',...$this->nested($this->int(1,2)),"    $throw",...($write ? ["    $write = 60;"] : []),...$this->nested(1)];
        $this->caught=$was;
        $l=[...$l,$this->of(['} catch (\\App\\Fz\\Oops $e) {','} catch (\\LogicException|\\App\\Fz\\Oops $e) {']),"    $seen",...$this->nested(1),'} catch (\\Throwable $e) {',"    $seen",...($write && $this->chance(50) ? ["    {$write}++;"] : [])];
        // PHP refuses a jump out of a finally.
        if ($this->chance(50)) { [$loops,$this->loops]=[$this->loops,0]; $l=[...$l,'} finally {',...$this->nested(1)]; $this->loops=$loops; }
        return [...$l,'}'];
    }
    private function makeBoundCallback(): array { $l=[]; $list=$this->need('list',$l); $n=$this->need('int',$l); $x=$this->fresh('x'); $body=$this->inClosure(fn()=>$this->nested(2),true,[$x=>'int',$n=>'int']); return [...$l,"collect($list)->each(function (int $x) use (&$n, &\$log) {",...$body,...($this->chance(30)?["    if ($x > 3) return false;"]:[]),"    $n += $x;",'});',$this->check($n,'int')]; }

    // --- The value of the checks --------------------------------------------

    /** The program with the recorder or, given what it recorded, with the assertions. */
    public function write(array $lines, ?array $seen=null, ?int $wrong=null): array
    {
        return array_values(array_filter(array_map(fn($line)=>preg_replace_callback('~/\*#(\d+)\*/~',function($m) use ($seen,$wrong) {
            $n=(int)$m[1]; [$kind,$expr,$type,$salt]=$this->kinds[$n]; $raw=$this->kinds[$n][4] ?? null;
            if ($seen===null) return $kind==='raw' ? "$raw[0] \\fz_seen($n);" : ($kind==='log' ? "\$log[] = \\fz_seen($n, $expr);" : "\\fz_seen($n, $expr);");
            if ($kind==='raw') return $raw[$n===$wrong ? 1 : 0];
            if ($kind==='log') return "\$log[] = $expr;";
            return self::assertion($expr,$seen[$n] ?? [],$salt,$n===$wrong);
        },$line),$lines),static fn($line)=>trim($line)!==''));
    }

    private static function assertion(string $expr, array $values, int $salt, bool $wrong): string
    {
        $value = $values[$salt % max(1,count($values))] ?? null;
        $same = count(array_unique(array_map(serialize(...),$values)))<2;
        $lit = self::literal($value);
        if (!$same) {
            if ($wrong) return "expect($expr)->not->toBe($lit);";
            $all = self::literal(array_values(array_unique($values,SORT_REGULAR)));
            return $salt%2 ? "expect($expr)->toBeIn($all);" : "expect(in_array($expr, $all, true))->toBeTrue();";
        }
        $forms = ["expect($expr)->toBe($lit);","expect($expr)->toBe($lit);","expect($expr)->toEqual($lit);","expect($expr === $lit)->toBeTrue();"];
        $bad = ["expect($expr)->not->toBe($lit);","expect($expr !== $lit)->toBeTrue();","expect($expr)->toBeNull()->and(1)->toBe(1);"];
        if ($value===null) { $forms[]="expect($expr)->toBeNull();"; $bad=["expect($expr)->not->toBeNull();","expect($expr)->toBe(0);"]; }
        if (is_bool($value)) { $forms[]="expect($expr)->toBe".ucfirst($lit).'();'; $bad[]="expect($expr)->toBe".($value?'False':'True').'();'; }
        if (is_int($value)) { $m=$value+1; array_push($forms,"expect($expr)->toBeInt()->toBeLessThan($m);","expect($expr)->not->toBe($m);","expect($expr)->toEqual('$value');"); array_push($bad,"expect($expr)->toBe($m);","expect($expr)->toBeGreaterThan($value);","expect($expr)->toBeInt()->and($expr)->toBe('$value');"); }
        if (is_string($value)) { array_push($forms,"expect($expr)->toBeString()->toHaveLength(".mb_strlen($value).');'); $bad[]="expect($expr)->toBe($lit.'!');"; }
        if (is_array($value)) {
            $c=count($value); array_push($forms,"expect($expr)->toHaveCount($c);","expect($expr)->toBeArray()->toBe($lit);"); array_push($bad,"expect($expr)->toHaveCount($c + 1);","expect($expr)->toBe([...$lit, 0]);");
            if ($c) { $k=array_key_first($value); $key=self::literal($k); $forms[]="expect($expr)->toHaveKey($key);"; $forms[]="expect({$expr})->toMatchArray([$key => ".self::literal($value[$k]).']);'; if ($c>1 && array_is_list($value) && array_reverse($value)!==$value) $bad[]="expect($expr)->toBe(".self::literal(array_reverse($value)).');'; }
        }
        $forms=$wrong ? $bad : $forms;
        return $forms[$salt % count($forms)];
    }

    public static function literal(mixed $value): string
    {
        if (is_array($value)) {
            $out=[]; foreach ($value as $k=>$v) $out[]=(array_is_list($value) ? '' : var_export($k,true).' => ').self::literal($v);
            return '['.implode(', ',$out).']';
        }
        if (is_string($value) && !mb_check_encoding($value,'UTF-8')) return '"'.preg_replace_callback('~.~s',static fn($m)=>sprintf('\\x%02X',ord($m[0])),$value).'"';
        return is_null($value) || is_bool($value) ? strtolower(var_export($value,true)) : var_export($value,true);
    }

    public function start(array $vars): void { $this->vars=$vars; foreach ($vars as $n=>$_) $this->fixed[$n]=true; }
    public function expectations(array $seen): array { return array_values(array_filter(array_keys($this->kinds),fn($n)=>$this->kinds[$n][0]!=='log' && isset($seen[$n]) && !isset($this->safe[$n]))); }
}

final class Suite
{
    public function __construct(private Random\Randomizer $random, private int $fails) {}

    private function of(array $o): mixed { return $o[$this->random->getInt(0,count($o)-1)]; }

    /** @return ?array{0:string,1:bool} */
    public function test(string $id): ?array
    {
        $form=$this->random->getInt(1,100);
        if ($form>65) return $this->small($id);
        $program=new Program($this->random,$id);
        $rows=null; $params=''; $with='';
        if ($form<=25) {
            [$params,$with,$rows,$vars]=$this->of([
                ['int $a',"->with([1, 2, 5])",[[1],[2],[5]],['$a'=>'int']],
                ['int $a, string $b',"->with([[1, 'x'], [2, 'y']])",[[1,'x'],[2,'y']],['$a'=>'int','$b'=>'str']],
                ['int $a, string $b',"->with([1, 3])->with(['u', 'w'])",[[1,'u'],[1,'w'],[3,'u'],[3,'w']],['$a'=>'int','$b'=>'str']],
                ['array $c, bool $d',"->with(['first' => [[1, 2], true], 'second' => [[], false]])",[[[1,2],true],[[],false]],['$c'=>'list','$d'=>'bool']],
                ['?int $m',"->with(['none' => null, 'some' => 3])",[[null],[3]],['$m'=>'?int']],
                ['int $a',$this->random->getInt(1,4)>1 ? "->with(['row 1' => 2, 'row 2' => 4])" : "->with(function () { foreach ([1, 2] as \$x) { yield \"row \$x\" => \$x * 2; } })",[[2],[4]],['$a'=>'int']],
            ]);
            $program->start($vars);
        }
        $lines=['$log = [];','$empty = [];',"\$zz = 0;",...$program->block($this->random->getInt(2,5))];
        $last=$program->check('$log','array'); $n=array_key_last($program->kinds); $program->kinds[$n]=['expect','$log','array',0];
        $lines[]=$last;
        $seen=self::record($program->write($lines),$params,$rows ?? [[]]);
        if ($seen===null) return null;
        $wrong=null;
        if ($this->random->getInt(1,100)<=$this->fails && ($can=$program->expectations($seen))) $wrong=$this->of($can);
        $body=implode("\n",array_map(static fn($l)=>'    '.$l,$program->write($lines,$seen,$wrong)));
        return ["test('$id', function ($params) {\n$body\n})$with;\n",$wrong!==null];
    }

    /** One expectation or a few about any values, right or wrong: Pest tells. */
    private function small(string $id): array
    {
        $program=new Program($this->random,$id);
        $types=['int','str','bool','list','map','words','?int','?str','float','suit','box','fn','null'];
        $any=fn(int $deep=1)=>($type=$this->of($types))==='null' ? 'null' : $program->expr($type,$deep);
        $value=fn(string $type)=>$program->expr($type,1);
        $near=fn(string $x)=>$this->of([$x,$x,$any()]);
        $matcher=function(string $x) use ($any,$value,$near): string {
            return $this->of([
                fn()=>"toBe({$near($x)})",fn()=>"toEqual({$near($x)})",fn()=>'toBeTrue()',fn()=>'toBeFalse()',fn()=>'toBeNull()',fn()=>'toBeEmpty()',fn()=>'toBeTruthy()',fn()=>'toBeFalsy()',
                fn()=>"toBeGreaterThan({$value('int')})",fn()=>"toBeLessThanOrEqual({$value('int')})",fn()=>"toBeBetween({$value('int')}, {$value('int')})",fn()=>"toHaveCount({$this->random->getInt(0,3)})",fn()=>"toContain({$value($this->of(['int','str']))})",
                fn()=>"toContain({$value('int')}, {$value('int')})",fn()=>"toContainEqual({$value('str')})",fn()=>"toHaveKey({$this->of(["'a'","'b'",'0','1'])})",fn()=>"toHaveKey('a', {$value('int')})",fn()=>"toHaveKeys(['a', 'b'])",fn()=>"toHaveLength({$this->random->getInt(0,4)})",
                fn()=>"toMatchArray({$value('map')})",fn()=>"toEqualCanonicalizing({$near($x)})",fn()=>"toEqualWithDelta({$value('float')}, 0.5)",fn()=>"toBeIn({$value($this->of(['list','words']))})",fn()=>'toBeInt()',fn()=>'toBeString()',fn()=>'toBeArray()',fn()=>'toBeBool()',fn()=>'toBeFloat()',
                fn()=>'toBeNumeric()',fn()=>'toBeScalar()',fn()=>'toBeIterable()',fn()=>'toBeObject()',fn()=>'toBeCallable()',fn()=>"toBeInstanceOf(\\App\\Fz\\{$this->of(['Box','HasLabel','Suit','Crate'])}::class)",fn()=>"toStartWith({$value('str')})",fn()=>"toEndWith({$value('str')})",fn()=>"toMatch('/{$this->of(['a','\\d+','^b','e$'])}/')",
                fn()=>"toHaveProperty('{$this->of(['n','tag','zip'])}')",fn()=>"toHaveProperty('n', {$value('int')})",fn()=>"toBeJson()",fn()=>'toBeUppercase()',fn()=>'toBeLowercase()',fn()=>'toBeAlpha()',fn()=>'toBeDigits()',fn()=>'toBeList()',fn()=>'toContainOnlyInstancesOf(\\App\\Fz\\Suit::class)',fn()=>"toHaveSameSize({$value('list')})",
            ])();
        };
        $chain=function(string $x,string $code) use ($matcher): string { for ($i=$this->random->getInt(1,2);$i>0;--$i) $code.=($this->random->getInt(1,4)===1 ? '->not' : '').'->'.$matcher($x); return $code; };
        $x=$any();
        $lines=$this->of([
            fn()=>[$chain($x,"expect($x)").';'],fn()=>[$chain($x,"expect($x)").';'],fn()=>[$chain($any(),$chain($x,"expect($x)")."->and({$any()})").';'],
            fn()=>["\$x = $x;",$chain('$x','expect($x)').';',$chain('$x','expect($x)').';'],
            fn()=>["expect({$value('list')})->each->".($this->of(['','not->'])).$matcher('2').';'],
            fn()=>["expect({$value('list')})->each(fn (\$e) => \$e->".$matcher('2').');'],
            fn()=>["expect({$value($this->of(['list','words','map']))})->sequence(fn (\$e) => \$e->{$matcher('1')}, fn (\$e, \$k) => \$k->{$matcher('1')});"],
            fn()=>["expect({$value('list')})->sequence({$value('int')}, {$value('int')});"],
            fn()=>["\$b = {$value('box')};",$this->of(["expect(\$b)->n->{$matcher('3')}->tag->{$matcher("'box'")};","expect(\$b->items)->{$matcher('[1]')};","expect(\$b)->toHaveProperties(['n' => {$value('int')}, 'tag' => {$value('str')}]);","expect(\$b)->next->toBeNull()->items->{$matcher('[]')};"])],
            fn()=>["expect(fn () => (new \\App\\Fz\\Box({$value('int')}))->{$this->of(['check('.$value('int').')',"fail('no {$this->random->getInt(1,3)}')"])})->".$this->of(['','','not->']).$this->of(["toThrow(\\App\\Fz\\Oops::class)","toThrow(\\App\\Fz\\Oops::class, 'no 1')","toThrow('too')","toThrow(\\LogicException::class)","toThrow(new \\App\\Fz\\Oops('no 1'))","toThrow(\\RuntimeException::class)"]).';'],
            fn()=>["expect($x)->when({$value('bool')}, fn (\$e) => \$e->{$matcher($x)})->unless({$value('bool')}, fn (\$e) => \$e->{$matcher($x)});"],
            fn()=>["expect({$value('str')})->json()->{$matcher('[1]')};"],
            fn()=>["expect({$value('int')} > 3)->toBeTrue('own message');"],
        ])();
        $body=implode("\n",array_map(static fn($line)=>'    '.$line,$lines));
        return match ($this->random->getInt(1,12)) {
            1=>["describe('$id', function () {\n    beforeEach(function () { \$this->n = {$value('int')}; \$this->seen = ['outer']; });\n    describe('in', function () {\n        beforeEach(function () { \$this->seen[] = 'inner'; \$this->n++; });\n".
                "        afterEach(function () { expect(\$this->n)->toBeLessThan({$this->random->getInt(4,12)}); });\n        test('hooks', function () {\n    expect(\$this->n)->{$matcher('4')};\n    \$this->n += 3;\n    expect(\$this->seen)->toBe(['outer', 'inner']);\n        });\n    });\n    test('own', function () { expect(\$this->seen)->{$matcher("['outer']")}; });\n});\n",false],
            2=>["test('$id', function (\$a, \$b) {\n    expect(\$a)->{$matcher('$b')};\n})->with([[{$any(2)}, {$any(2)}], 'named' => [{$any(2)}, {$any(2)}]]);\n",false],
            3=>["test('$id', function (\$a, \$b) {\n    expect(\$a)->{$matcher('$b')};\n})->with([{$value('int')}, {$value('str')}])->with([{$value('int')}, {$value('str')}]);\n",false],
            4=>["test('$id', function () {\n    if ({$value('bool')}) \$this->markTestSkipped('later');\n$body\n})".$this->of(['','->skip(false)',"->skip(fn () => {$value('bool')}, 'why')",'->skip()','->todo()','->repeat(2)']).";\n",false],
            5=>["test('$id', function () {\n    (new \\App\\Fz\\Box(2))->check({$this->random->getInt(4,7)});\n    expect(true)->toBeTrue();\n})->throws(\\App\\Fz\\Oops::class".$this->of(['',", 'too big: 6'"]).");\n",false],
            6=>["it('$id')->expect($x)->{$matcher($x)};\n",false],
            default=>["test('$id', function () {\n$body\n});\n",false],
        };
    }

    /** Values by check, or null when the program throws, warns or runs for long. */
    private static function record(array $lines, string $params, array $rows): ?array
    {
        $GLOBALS['fz_seen']=[];
        $GLOBALS['fz_ticks']=0;
        $code="declare(ticks=1); return function ($params) {\n".implode("\n",$lines)."\n};";
        try {
            $fn=eval($code);
            foreach ($rows as $row) Closure::bind($fn,new class { public mixed $n, $list, $box, $map; })(...$row);
        } catch (ParseError $e) {
            fwrite(STDERR,$e->getMessage()." in:\n$code\n");
            exit(1);
        } catch (Throwable) {
            return null;
        }
        foreach ($GLOBALS['fz_seen'] as $values) if (count($values)>60) return null;
        return $GLOBALS['fz_seen'];
    }
}

// Enough of Pest to run a right expectation: it does nothing.
final class Anything { public function __get(string $n): static { return $this; } public function __call(string $n, array $a): static { return $this; } }
function fz_seen(int $n, mixed $value=null): mixed { $GLOBALS['fz_seen'][$n][]=$value; if (count($GLOBALS['fz_seen'][$n])>500) throw new RuntimeException('long'); return $value; }
function expect(mixed $v=null): object { return new Anything; }
const FUNCTIONS=<<<'SRC'
function fz_bump(int &$n, int $by = 1): int { $n += $by; return $n; }
function fz_find(array $in, int $min): ?int { foreach ($in as $i => $x) { if ($x < 0) continue; if ($x > $min) return $x; } return null; }
function fz_fib(int $n): int { return $n < 3 ? 1 : fz_fib($n - 1) + fz_fib($n - 2); }
function fz_push(array &$to, int ...$more): int { foreach ($more as $m) { $to[] = $m; } return count($to); }
SRC;

[,$seed,$files,$cases,$dir,$autoload]=$argv;
$fails=30;
foreach ($argv as $arg) if (str_starts_with($arg,'--fails=')) $fails=(int)substr($arg,8);
set_error_handler(static function(int $level,string $message) { throw new ErrorException($message,0,$level); });
ini_set('memory_limit','1G');
require $autoload;
foreach (['HasLabel','Suit','Oops','Box','Crate','Point','Temp','Svc','Six'] as $class) require __DIR__."/app/$class.php";
eval(FUNCTIONS);
// A program that appends to the list it empties never ends.
register_tick_function(static function() { if (++$GLOBALS['fz_ticks']>5000) throw new RuntimeException('long'); });
$wrong=$total=$dropped=0;
for ($f=0;$f<(int)$files;++$f) {
    $suite=new Suite(new Random\Randomizer(new Random\Engine\Mt19937((int)$seed*1000+$f)),$fails);
    $name=sprintf('S%dF%02d',$seed,$f);
    $code="<?php\n\n".preg_replace('~\bfz_~','fz'.strtolower($name).'_',FUNCTIONS)."\n";
    for ($c=0;$c<(int)$cases;) {
        $test=$suite->test(sprintf('c%03d',$c));
        if (!$test) { ++$dropped; continue; }
        $code.="\n".preg_replace('~\bfz_~','fz'.strtolower($name).'_',$test[0]);
        $wrong+=(int)$test[1]; ++$total; ++$c;
    }
    file_put_contents("$dir/{$name}Test.php",$code);
}
fwrite(STDERR,"$total programs, $wrong with a wrong check, $dropped dropped\n");
