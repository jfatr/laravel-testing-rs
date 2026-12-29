<?php
declare(strict_types=1);

require_once __DIR__.'/browser-grammar.php';

// The selectors of a browser test's Rust: what each one can be when the test runs, and whether the direct
// engine reads it as Playwright does.
final class BrowserSelectors
{
    // A part of a selector that a value fills in as the test runs: a number, a text that is quoted by then,
    // or any other text.
    public const NUMBER=1, QUOTED=2, TEXT=3;
    private const MOST=32;
    // Where each bracket of the code closes, and opens.
    private array $closes=[];
    private array $opens=[];
    // What was found about each name. A long page asks for the same ones many times.
    private array $changed=[];
    private array $looping=[];
    private array $lets=[];
    private ?array $given=null;
    private ?array $mayLoop=null;
    private ?array $mayChange=null;

    // Rust without the content of its strings, those, and the PHP that each `app.call` runs.
    public function __construct(private string $code,private array $texts,private array $services=[])
    {
        preg_match_all("/'(?:\\\\.|[^'\\\\])'|[()\\[\\]{}]/",$code,$found,PREG_OFFSET_CAPTURE);
        $open=[];
        foreach ($found[0] as [$sign,$at]) {
            if (strlen($sign)>1) continue;
            if (str_contains('([{',$sign)) { $open[]=$at; continue; }
            $from=array_pop($open);
            if ($from===null) break;
            $this->closes[$from]=$at;
            $this->opens[$at]=$from;
        }
    }

    // --- What a selector can be ------------------------------------------------------------------

    // The selectors in the code, each as [the call before it, the ways it can be, where its argument is]. A
    // way is a list of texts and of the parts above.
    public function all(): array
    {
        preg_match_all('/(?:\.locator|\bpage\.(?:click|fill|text)|'.
            '\bbrowser\.(?:assert_visibility|assert_enabled|first_visible|first_enabled|poll_visibility|wait_until_gone|optional_visibility|'.
            'sample_visible|sample_count|sample_enabled)|\bbrowser_(?:first_number|fields?|click|capture))\s*(?=\()/',$this->code,$calls,PREG_OFFSET_CAPTURE);
        $selectors=[];
        foreach ($calls[0] as [$call,$at]) {
            $open=$at+strlen($call);
            $arguments=isset($this->closes[$open]) ? $this->arguments($open) : [];
            // browser_capture(&page, None, ...) takes the whole page.
            if ($call==='browser_capture' && trim(substr($this->code,...self::span($arguments[1] ?? [0,0])))==='None') continue;
            $argument=$arguments[preg_match('/^(?:\.locator|page\.)/',$call) ? 0 : 1] ?? null;
            if ($argument && preg_match('/^\s*Some\((?=.*\)\s*$)/Ds',substr($this->code,...self::span($argument)),$some)) {
                $from=$argument[0]+strlen($some[0]);
                $argument=[$from,$this->closes[$from-1]];
            }
            $selectors[]=[$call,$argument ? $this->ways(...$argument) ?: [[self::TEXT]] : [[self::TEXT]],$argument];
        }
        return $selectors;
    }

    private static function span(array $argument): array
    {
        return [$argument[0],$argument[1]-$argument[0]];
    }

    // Each argument between a bracket and its end, as offsets.
    private function arguments(int $open): array
    {
        $end=$this->closes[$open];
        $arguments=[];
        $from=$open+1;
        for ($at=$from;$at<$end;$at++) {
            if (isset($this->closes[$at])) $at=$this->closes[$at];
            elseif ($this->code[$at]===',') { $arguments[]=[$from,$at]; $from=$at+1; }
        }
        if (trim(substr($this->code,$from,$end-$from))!=='') $arguments[]=[$from,$end];
        return $arguments;
    }

    // What an expression can give. Whatever isn't known here is a text that can be anything.
    private function ways(int $from,int $end,int $depth=0): array
    {
        $unknown=[[self::TEXT]];
        if ($depth>60) return $unknown;
        while ($from<$end && str_contains(" \n\t&*",$this->code[$from])) $from++;
        while ($end>$from && str_contains(" \n\t?",$this->code[$end-1])) $end--;
        $source=substr($this->code,$from,$end-$from);
        $read=fn(int $from,int $end): array=>$this->ways($from,$end,$depth+1);
        if (preg_match('/^Some\((.*)\)$/Ds',$source,$some)) return $read($from+5,$from+5+strlen($some[1]));
        if (preg_match('/^@(\d+)@$/D',$source,$text)) return [[$this->texts[(int)$text[1]]]];
        if (preg_match('/^-?\d+(?:i64)?$/D',$source)) return [[(string)(int)$source]];
        if (preg_match('/^[a-z_]\w*$/D',$source)) return $this->named($source,$from,$depth);
        if (preg_match('/^if\b/',$source)) return $this->branches($from,$end,$depth);
        // `$a ?? $b`. A null gives nothing here.
        if (preg_match('/^match\s+([^{}]+?)\s*\{\s*Null\s*=>\s*(?=\{)/',$source,$match,PREG_OFFSET_CAPTURE)) {
            $other=$from+strlen($match[0][0]);
            if (!preg_match('/\G,\s*found\s*=>\s*found\s*\}$/AD',$source,$rest,0,$this->closes[$other]+1-$from)) return $unknown;
            [$first,$second]=[$this->ways(...$this->source($from+$match[1][1],$from+$match[1][1]+strlen($match[1][0])),depth:$depth+1),$this->last($other,$depth)];
            return count($first)+count($second)>self::MOST ? $unknown : [...$first,...$second];
        }
        if ($source==='Null') return [];
        if ($source!=='' && ($this->closes[$from] ?? null)===$end-1) {
            if ($source[0]==='(') return $read($from+1,$end-1);
            if ($source[0]==='{') return $this->last($from,$depth);
        }
        $open=$this->opens[$end-1] ?? null;
        if ($open===null || $open<=$from || $source[-1]!==')') return $unknown;
        $head=substr($this->code,$from,$open-$from);
        $arguments=$this->arguments($open);
        if (preg_match('/\.get$/D',$head) && count($arguments)===1) return $this->oneOf($from,$from+strlen($head)-4,$arguments[0],$depth) ?? $unknown;
        if (preg_match('/^(.*\S)\s*\.(?:clone|as_str|to_owned|into|to_string|concat_bytes)$/sD',$head,$value) && !$arguments) {
            return $read($from,$from+strlen($value[1]));
        }
        if (in_array($head,['text','browser_string','String::from_utf8','Int'],true) && count($arguments)===1) return $read(...$arguments[0]);
        if ($head==='serde_json::to_string') return [[self::QUOTED]];
        if (preg_match('/^(.*\])\s*\.concat$/sD',$head,$list) && !$arguments && ($this->closes[$from] ?? null)===$from+strlen($list[1])-1) {
            return $this->joined(array_map(static fn($part)=>$read(...$part),$this->arguments($from)));
        }
        $operation=$arguments ? trim(substr($this->code,$arguments[0][0],$arguments[0][1]-$arguments[0][0])) : '';
        $operation=preg_match('/^@(\d+)@$/D',$operation,$text) ? $this->texts[(int)$text[1]] : null;
        if (str_ends_with($head,'.binary') && $operation==='concat' && count($arguments)===2) {
            return $this->joined([$read($from,$open-strlen('.binary')),$read(...$arguments[1])]);
        }
        if (!in_array($head,['app.scalar','app.call'],true) || count($arguments)!==($head==='app.call' ? 2 : 3)) return $unknown;
        [$values,$end]=end($arguments);
        while ($values<$end && $this->code[$values]!=='[') $values++;
        if (!isset($this->closes[$values])) return $unknown;
        $given=$this->arguments($values);
        if ($head==='app.call') return $this->printed((int)trim(substr($this->code,...[$arguments[0][0],$arguments[0][1]-$arguments[0][0]])),$given,$read) ?? $unknown;
        if (in_array($operation,['concat','cast_string'],true) || ($operation==='string' && count($given)===1)) {
            // PHP writes a null as nothing.
            return $this->joined(array_map(static fn($part)=>$read(...$part) ?: [['']],$given));
        }
        if ($operation==='implode' && count($given)===2 && ($items=$this->items(...$given[1],depth:$depth))!==null) {
            $parts=[];
            foreach ($items as $n=>[,$item]) array_push($parts,...($n ? [$read(...$given[0])] : []),...[$read(...$item) ?: [['']]]);
            return $this->joined($parts);
        }
        if ($operation==='lookup' && count($given)===2) return $this->oneOf(...$given[0],key:$given[1],depth:$depth,orNull:true) ?? $unknown;
        return $unknown;
    }

    // Where a name gets its value, or the same place for anything else.
    private function source(int $from,int $end): array
    {
        while ($from<$end && str_contains(" \n\t&*(",$this->code[$from]) && ($this->code[$from]!=='(' || ($this->closes[$from] ?? 0)===$end-1)) {
            if ($this->code[$from]==='(') $end--;
            $from++;
        }
        while ($end>$from && str_contains(" \n\t?",$this->code[$end-1])) $end--;
        if (preg_match('/^([a-z_]\w*)(?:\.clone\(\))?$/D',substr($this->code,$from,$end-$from),$name) && ($value=$this->given($name[1],$from))) return $this->source(...$value);
        return [$from,$end];
    }

    // Each key and value of an array that the code writes down, as offsets, or null.
    private function items(int $from,int $end,int $depth): ?array
    {
        if ($depth>60) return null;
        [$from,$end]=$this->source($from,$end);
        $source=substr($this->code,$from,$end-$from);
        if (preg_match('/^Array\(vec!(?=\[)/',$source,$start)) {
            $open=$from+strlen($start[0]);
            if ($this->closes[$from+5]!==$end-1 || $this->closes[$open]!==$end-2) return null;
            $items=[];
            foreach ($this->arguments($open) as [$at,$to]) {
                while ($this->code[$at]===' ' || $this->code[$at]==="\n") $at++;
                $pair=$this->code[$at]==='(' ? $this->arguments($at) : [];
                if (count($pair)!==2) return null;
                $items[]=$pair;
            }
            return $items;
        }
        // An array inside another: that of a literal key.
        $open=$this->opens[$end-1] ?? null;
        if ($open===null || !str_ends_with(substr($this->code,$from,max(0,$open-$from)),'.get')) return null;
        $chosen=$this->chosen($from,$open-4,$this->arguments($open)[0],$depth+1);
        return $chosen && count($chosen)===1 ? $this->items(...$chosen[0],depth:$depth+1) : null;
    }

    // The values that a key can choose from an array, as offsets: one if it is known, or any of them.
    private function chosen(int $from,int $end,array $key,int $depth): ?array
    {
        $items=$this->items($from,$end,$depth);
        if ($items===null) return null;
        $wanted=$this->ways(...$key,depth:$depth+1);
        $found=[];
        foreach ($items as [$name,$value]) {
            $names=$this->ways(...$name,depth:$depth+1);
            if (count($names)!==1 || count($names[0])!==1 || !is_string($names[0][0])) return null;
            // The last of two with the same key is the one that PHP keeps.
            $found[$names[0][0]]=$value;
        }
        if (array_any($wanted,static fn($way)=>(bool)array_filter($way,'is_int'))) return array_values($found);
        $wanted=array_unique(array_map(static fn($way)=>implode('',$way),$wanted));
        return array_values(array_intersect_key($found,array_flip($wanted)));
    }

    private function oneOf(int $from,int $end,array $key,int $depth,bool $orNull=false): ?array
    {
        $chosen=$this->chosen($from,$end,$key,$depth);
        if ($chosen===null || (!$chosen && !$orNull)) return null;
        $ways=[];
        foreach ($chosen as $value) array_push($ways,...$this->ways(...$value,depth:$depth+1));
        return count($ways)>self::MOST ? null : $ways;
    }

    // What sprintf() writes with a format that the code shows.
    private function printed(int $id,array $given,Closure $read): ?array
    {
        if (!preg_match('/^[01]\\\\sprintf\(\$args\[0\](?:, \$args\[\d+\])*\)$/D',$this->services[$id] ?? '')) return null;
        $format=$read(...array_shift($given));
        if (count($format)!==1 || count($format[0])!==1 || !is_string($format[0][0])) return null;
        $parts=[];
        foreach (preg_split('/(%.)/s',$format[0][0],-1,PREG_SPLIT_DELIM_CAPTURE) as $part) {
            if ($part==='') continue;
            if ($part[0]!=='%') { $parts[]=[[$part]]; continue; }
            if ($part==='%%') { $parts[]=[['%']]; continue; }
            if (!in_array($part,['%s','%d'],true) || !$given) return null;
            $value=$read(...array_shift($given));
            $parts[]=$part==='%d' ? [[self::NUMBER]] : ($value ?: [['']]);
        }
        return $this->joined($parts);
    }

    // Every way of each part, one after another.
    private function joined(array $parts): array
    {
        $ways=[[]];
        foreach ($parts as $part) {
            $next=[];
            foreach ($ways as $way) foreach ($part as $more) $next[]=[...$way,...$more];
            if (count($next)>self::MOST) return [[self::TEXT]];
            $ways=$next;
        }
        return $ways;
    }

    // `if a { x } else if b { y } else { z }`, any of whose values it can be.
    private function branches(int $from,int $end,int $depth): array
    {
        $ways=[];
        for ($at=$from;;) {
            // The condition can hold blocks: the branch is the one that `else` or the end follows.
            for ($at++;;$at++) {
                if ($at>=$end) return [[self::TEXT]];
                if (!isset($this->closes[$at])) continue;
                $close=$this->closes[$at];
                if ($this->code[$at]==='{' && preg_match('/\G\s*else\b/A',$this->code,$else,0,$close+1)) break;
                if ($this->code[$at]==='{' && $close===$end-1) break;
                $at=$close;
            }
            array_push($ways,...$this->last($at,$depth));
            if (count($ways)>self::MOST) return [[self::TEXT]];
            if ($close===$end-1) return isset($else[0]) || $ways ? $ways : [[self::TEXT]];
            $at=$close+1+strlen($else[0]);
        }
    }

    // The value of a block, which is what follows its last semicolon.
    private function last(int $open,int $depth): array
    {
        $end=$this->closes[$open];
        $from=$open+1;
        for ($at=$from;$at<$end;$at++) {
            if (isset($this->closes[$at])) $at=$this->closes[$at];
            elseif ($this->code[$at]===';') $from=$at+1;
        }
        return trim(substr($this->code,$from,$end-$from))==='' ? [[self::TEXT]] : $this->ways($from,$end,$depth+1);
    }

    // What a name holds where it is used.
    private function named(string $name,int $at,int $depth): array
    {
        $unknown=[[self::TEXT]];
        if ($this->isChanged($name)) return $unknown;
        $word='(?<![\w.])'.$name.'\b';
        $loops=$this->loops($name);
        if ($loops) {
            if (preg_match("/$word\\s*(?::[^=;]+)?=(?!=)/",$this->code)) return $unknown;
            if ($loops===preg_match_all('/\bfor\s+'.$name.'\s+in\s+0\.\./',$this->code)) return [[self::NUMBER]];
            return $loops===1 ? $this->looped($name,$at,$depth) ?? $unknown : $unknown;
        }
        $value=$this->given($name,$at);
        if (!$value) return $unknown;
        [$from,$end]=$value;
        if (preg_match('/\bas i64\s*$/D',substr($this->code,$from,$end-$from))) return [[self::NUMBER]];
        $ways=$this->ways($from,$end,$depth+1);
        // The test stops here when it isn't a number.
        if ($ways===$unknown && preg_match('/\G;\s*if !matches!\(&'.$name.', Int\(_\)\) \{ return Err/A',$this->code,$check,0,$end)) return [[self::NUMBER]];
        return $ways;
    }

    // Whether anything but a `let` can give a name its value, or change it.
    private function isChanged(string $name): bool
    {
        // One look at the code finds the few names that can be, and only those are looked for one by one.
        $this->mayChange??=$this->wordsOf('/&mut\s+(\w+)/','/(?<![\w.])(\w+)\s*(?:[-+*\/%|&^]|<<|>>)=/','/(?<![\w.])(\w+)\.(?:push|put|set_path|insert|clear|truncate|pop|remove|retain|extend|replace_range|take)/',
            '/\|([^|;{}()]*)(?=\|)/','/\b[A-Z]\w*\(((?:ref\s+|mut\s+)*\w+)\)\s*(?:=|\||if\b)/','/\blet\s*\(([^)]*)/');
        return isset($this->mayChange[$name]) && ($this->changed[$name]??=$this->findsChange($name));
    }

    // How many loops give the name its value.
    private function loops(string $name): int
    {
        $this->mayLoop??=$this->wordsOf('/\bfor\s+([^;{}]*)/');
        return !isset($this->mayLoop[$name]) ? 0 : $this->looping[$name]??=(int)preg_match_all('/\bfor\s+[^;{}]*?(?<![\w.])'.$name.'\b[^;{}]*?\bin\b/',$this->code);
    }

    // The words in what each pattern takes, as keys.
    private function wordsOf(string ...$patterns): array
    {
        $words=[];
        foreach ($patterns as $pattern) {
            preg_match_all($pattern,$this->code,$found);
            foreach ($found[1] as $text) {
                preg_match_all('/\w+/',$text,$each);
                $words+=array_flip($each[0]);
            }
        }
        return $words;
    }

    private function findsChange(string $name): bool
    {
        $word='(?<![\w.])'.$name.'\b';
        return preg_match("/&mut\\s+$name\\b|$word\\s*(?:[-+*\\/%|&^]|<<|>>)=|$word\\.(?:push|push_str|push_item|put|set_path|insert|insert_str|clear|truncate|pop|remove|retain|extend|replace_range|take)\\b/",$this->code) ||
            preg_match("/\\|[^|;{}()]*$word"."[^|;{}()]*\\||\\b[A-Z]\\w*\\((?:ref\\s+|mut\\s+)*$name\\)\\s*(?:=>|\\||if\\b)|\\b(?!Array\\()[A-Z]\\w*\\((?:ref\\s+|mut\\s+)*$name\\)\\s*=(?!=)|\\blet\\s*\\([^)]*$word/",$this->code);
    }

    // The value of the last `let` in sight, as offsets, if nothing else gives the name one.
    private function given(string $name,int $at): ?array
    {
        if ($this->isChanged($name) || $this->loops($name)) return null;
        $value=null;
        foreach ($this->lets[$name]??=$this->letsOf($name) as [$start,$from,$end]) {
            if ($end<$at && $this->isInSight($start,$at)) $value=[$from,$end];
        }
        return $value;
    }

    // Each `let` of a name, as [where it starts, where its value does, where that ends]. None if the name also gets
    // its value in another way.
    private function letsOf(string $name): array
    {
        // `let Array(_entries) = ... else { ... };` is the array itself.
        if ($this->given===null) {
            $this->given=[];
            preg_match_all('/(?<![\w.])(?:Array\(([a-z_]\w*)\)|([a-z_]\w*)\b)(?=(\s*(?::[^=;]+)?=)(?!=))/',$this->code,$all,PREG_SET_ORDER|PREG_OFFSET_CAPTURE);
            foreach ($all as [$whole,$array,$plain,$rest]) $this->given[$array[0] ?: $plain[0]][]=[$whole[0].$rest[0],$whole[1]];
        }
        $lets=[];
        foreach ($this->given[$name] ?? [] as [$text,$start]) {
            if (!preg_match('/\blet\s+(?:mut\s+)?$/D',substr($this->code,max(0,$start-20),min(20,$start)))) return [];
            $from=$start+strlen($text);
            for ($end=$from;$end<strlen($this->code) && $this->code[$end]!==';';$end++) $end=$this->closes[$end] ?? $end;
            if (str_starts_with($text,'Array(')) {
                if (!preg_match('/^(.*\S)\s+else\s*\{[^{}]*\}$/sD',substr($this->code,$from,$end-$from),$array)) return [];
                $end=$from+strlen($array[1]);
            }
            $lets[]=[$start,$from,$end];
        }
        return $lets;
    }

    // The keys or the values that a loop over an array takes one by one.
    private function looped(string $name,int $at,int $depth): ?array
    {
        if (!preg_match('/\bfor \((?:'.$name.', \w+|\w+, '.$name.')\) in (\w+) (?=\{)/',$this->code,$loop,PREG_OFFSET_CAPTURE)) return null;
        $open=$loop[0][1]+strlen($loop[0][0]);
        if ($at<$open || $at>$this->closes[$open]) return null;
        $items=$this->items($loop[1][1],$loop[1][1]+strlen($loop[1][0]),$depth+1);
        if (!$items) return null;
        $isKey=(bool)preg_match('/^for \('.$name.',/',$loop[0][0]);
        $ways=[];
        foreach ($items as $item) array_push($ways,...$this->ways(...$item[$isKey ? 0 : 1],depth:$depth+1));
        return count($ways)>self::MOST ? null : $ways;
    }

    // Whether no block that holds one place ends before the other.
    private function isInSight(int $from,int $at): bool
    {
        for ($place=$from;$place<$at;$place++) {
            if (isset($this->closes[$place])) $place=$this->closes[$place];
            elseif (isset($this->opens[$place])) return false;
            if ($place>=$at) return true;
        }
        return true;
    }

    // --- Whether both engines read it alike ------------------------------------------------------

    // Null when they do, or why the test stays on Playwright.
    public static function gap(array $way,bool $isField): ?string
    {
        $late='a selector known only as the test runs';
        $holes=array_filter($way,'is_int');
        if (!$holes) {
            $selector=implode('',$way);
            // A name without the signs of a selector is an id, a name or a text.
            return ($isField && !explicitBrowserSelector($selector)) || self::reads($selector) ? null : "the selector $selector";
        }
        if (count($way)===count($holes)) return $late;
        $example=implode('',array_map(self::example(...),$way));
        [$expression,$isChecked]=self::expression($way);
        // The words of a button can be any.
        if ($isChecked && $isField && !explicitBrowserSelector($example)) return $late;
        if ($expression!==null) return null;
        $before='';
        foreach ($way as $part) {
            if ($part===self::TEXT && !self::isQuoted($before)) return $late;
            $before.=self::example($part);
        }
        return self::unreadable($way);
    }

    public static function unreadable(array $way): string
    {
        return 'a selector such as '.implode('',array_map(self::example(...),$way));
    }

    // Whether some value makes a selector that both engines read alike of one that the translator can't prove, or
    // a name of a field or a button. It is checked when the test runs.
    public static function canBeRead(array $way,bool $isField): bool
    {
        return array_any(['x','#x','1','"x"','x=true'],static function (string $value) use ($way,$isField): bool {
            $selector=implode('',array_map(static fn($part)=>$part===self::TEXT ? $value : self::example($part),$way));
            return ($isField && !explicitBrowserSelector($selector)) || self::reads($selector);
        });
    }

    // Whether some value makes the engine read it. What the test gives in the end is for the engine to refuse.
    public static function fits(array $way): bool
    {
        $holes=array_filter($way,'is_int');
        // Too many to try.
        if (count($holes)>3) return true;
        $ways=[''];
        foreach ($way as $n=>$part) {
            $values=is_int($part) ? self::samples($way[$n-1] ?? '',$way[$n+1] ?? '') : [$part];
            $ways=array_merge(...array_map(static fn($value)=>array_map(static fn($before)=>$before.$value,$ways),$values));
        }
        return array_any($ways,self::reads(...));
    }

    // Values to try between these two parts: any, and the words that the place takes when it takes no other.
    private static function samples(int|string $before,int|string $after): array
    {
        $some=['x','1','#x','"x"','text','visible','true'];
        if (is_int($before)) return $some;
        if (preg_match('/\brole\s*=\s*([a-z]*)$/D',$before,$role)) {
            $end=is_string($after) && preg_match('/^[a-z]+/',$after,$letters) ? $letters[0] : '';
            // The two have every state between them.
            if ($role[1]==='' && $end==='') return ['button','treeitem'];
            preg_match_all("/(?<![a-z])$role[1]([a-z]*)$end(?![a-z])/",implode(' ',BrowserGrammar::selectors()->words('roles')),$rest);
            return $rest[1];
        }
        if (preg_match('/\[[a-z-]*$/D',$before)) return [...$some,'name','disabled','name="x"','checked','pressed','selected','expanded','level'];
        if (str_ends_with($before,'(')) return [...$some,'ltr'];
        if (preg_match('/:[a-z-]*$/D',$before)) return [...$some,'has-text','not','nth-child','role','label'];
        return $some;
    }

    private static function example(int|string $part): string
    {
        return match($part) { self::NUMBER=>'1', self::QUOTED=>'"x"', self::TEXT=>'x', default=>$part };
    }

    // What a value outside of quotes can be, and examples of it: any part of a name, a whole one, or digits.
    private const OUTSIDE=[
        ['[A-Za-z0-9_-]+',['x','1','-','_','x-1','1x','--']],
        ['(?:-?[A-Za-z_][A-Za-z0-9_-]*|[0-9]+)',['x','_','-x','x-1','1','23']],
        ['-?[A-Za-z_][A-Za-z0-9_-]*',['x','_','-x','x-1']],
        ['[0-9]+',['0','1','23']],
    ];

    // The expression that a selector matches when the test runs, or null when both engines may not read it alike,
    // and whether the test has to check it. Any text can stand between quotes, as it would for Playwright: one that
    // closes them makes the same other selector on both, or an error of the direct engine. Outside of them only a
    // name or a number can, and any other value is an error.
    public static function expression(array $way): array
    {
        $before=$expression='';
        $isChecked=false;
        foreach ($way as $n=>$part) {
            if ($part!==self::TEXT || self::isQuoted($before)) {
                // Rust reads \< as the beginning of a word, so only what has a meaning is escaped.
                $expression.=match($part) { self::NUMBER=>'-?[0-9]+', self::QUOTED=>'".*"', self::TEXT=>'.*',
                    default=>preg_replace('/[.\\\\+*?()|\[\]{}^$]/','\\\\$0',$part) };
                $before.=self::example($part);
                continue;
            }
            // A text or a path takes any value, and most of them are more than a name.
            [$parts]=self::split($before);
            if (preg_match('/^(?:(?:text|xpath)\s*=|["\'(\/.]{2}|["\'])/',end($parts))) return [null,false];
            // What begins a part, or follows a space, can be a selector itself.
            if (!preg_match('/[\w#.=(-]$/D',$before)) return [null,false];
            $after=implode('',array_map(self::example(...),array_slice($way,$n+1)));
            $allowed=null;
            foreach (self::OUTSIDE as $kind=>[$given,$examples]) {
                // Only after the beginning of a name can a value be any part of it.
                if ($kind===0 && !preg_match('/[\w-]$/D',$before)) continue;
                if ($kind<3 && str_ends_with($before,'(')) continue;
                if (!array_all($examples,static fn($value)=>self::reads($before.$value.$after))) continue;
                $allowed=$given;
                break;
            }
            if ($allowed===null) return [null,false];
            $expression.=$allowed;
            $before.=$examples[0];
            $isChecked=true;
        }
        return self::reads($before) ? ["(?s)^$expression$",$isChecked] : [null,false];
    }

    // Whether what follows is inside the quotes of the selector's last part.
    private static function isQuoted(string $before): bool
    {
        [$parts,$quote]=self::split($before);
        return $quote!==null && $quote!=='`' && !str_ends_with(preg_replace('/\\\\\\\\/','',end($parts)),'\\');
    }

    // The parts between `>>`, as Playwright splits them, and the quote that is still open.
    private static function split(string $selector): array
    {
        $parts=[''];
        $quote=null;
        for ($at=0;$at<strlen($selector);$at++) {
            $sign=$selector[$at];
            $part=&$parts[count($parts)-1];
            if ($sign==='\\') $sign.=$selector[++$at] ?? '';
            elseif ($sign===$quote) $quote=null;
            elseif ($quote===null && $sign==='>' && ($selector[$at+1] ?? '')==='>') { $at++; $parts[]=''; continue; }
            // An apostrophe in the text of text= is a letter.
            elseif ($quote===null && str_contains('"\'`',$sign) && !preg_match('/^\s*text\s*=.+$/D',$part)) $quote=$sign;
            $part.=$sign;
        }
        return [array_map('trim',$parts),$quote];
    }

    // Whether the direct engine reads a selector, which it does as Playwright.
    public static function reads(string $selector): bool
    {
        static $known=[];
        if (count($known)>5000) $known=[];
        return $known[$selector] ??= BrowserGrammar::selectors()->reads($selector);
    }
}
