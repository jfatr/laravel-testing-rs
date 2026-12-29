<?php
declare(strict_types=1);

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

    // Rust without the content of its strings, and those.
    public function __construct(private string $code,private array $texts)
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
            $selectors[]=[$call,$argument ? $this->ways(...$argument) : [[self::TEXT]],$argument];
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
        if ($source!=='' && ($this->closes[$from] ?? null)===$end-1) {
            if ($source[0]==='(') return $read($from+1,$end-1);
            if ($source[0]==='{') return $this->last($from,$depth);
        }
        $open=$this->opens[$end-1] ?? null;
        if ($open===null || $open<=$from || $source[-1]!==')') return $unknown;
        $head=substr($this->code,$from,$open-$from);
        $arguments=$this->arguments($open);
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
        if ($head==='app.scalar' && in_array($operation,['concat','cast_string'],true) && count($arguments)===3) {
            [$values,$end]=$arguments[2];
            while ($values<$end && $this->code[$values]!=='[') $values++;
            if (isset($this->closes[$values])) return $this->joined(array_map(static fn($part)=>$read(...$part),$this->arguments($values)));
        }
        return $unknown;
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

    // What a name holds where it is used: the value of the last `let` in sight, if nothing else gives it one.
    private function named(string $name,int $at,int $depth): array
    {
        $unknown=[[self::TEXT]];
        $word='(?<![\w.])'.$name.'\b';
        $range='/\bfor\s+'.$name.'\s+in\s+0\.\./';
        if (preg_match("/&mut\\s+$name\\b|$word\\s*(?:[-+*\\/%|&^]|<<|>>)=|$word\\.(?:push|push_str|insert|insert_str|clear|truncate|pop|remove|retain|extend|replace_range|take)\\b/",$this->code) ||
            preg_match("/\\|[^|;{}()]*$word"."[^|;{}()]*\\||\\b[A-Z]\\w*\\((?:ref\\s+|mut\\s+)*$name\\)\\s*(?:=>|=(?!=)|\\||if\\b)|\\blet\\s*\\([^)]*$word/",$this->code)) return $unknown;
        $loops=preg_match_all('/\bfor\s+[^;{}]*?'.$word.'[^;{}]*?\bin\b/',$this->code);
        preg_match_all("/$word\\s*(?::[^=;]+)?=(?!=)/",$this->code,$given,PREG_OFFSET_CAPTURE);
        if ($loops) return !$given[0] && $loops===preg_match_all($range,$this->code) ? [[self::NUMBER]] : $unknown;
        $value=null;
        foreach ($given[0] as [$text,$start]) {
            if (!preg_match('/\blet\s+(?:mut\s+)?$/D',substr($this->code,max(0,$start-20),min(20,$start)))) return $unknown;
            $from=$start+strlen($text);
            for ($end=$from;$end<strlen($this->code) && $this->code[$end]!==';';$end++) $end=$this->closes[$end] ?? $end;
            if ($end<$at && $this->isInSight($start,$at)) $value=[$from,$end];
        }
        if (!$value) return $unknown;
        [$from,$end]=$value;
        if (preg_match('/\bas i64\s*$/D',substr($this->code,$from,$end-$from))) return [[self::NUMBER]];
        $ways=$this->ways($from,$end,$depth+1);
        // The test stops here when it isn't a number.
        if ($ways===$unknown && preg_match('/\G;\s*if !matches!\(&'.$name.', Int\(_\)\) \{ return Err/A',$this->code,$check,0,$end)) return [[self::NUMBER]];
        return $ways;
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
        return "a selector such as $example";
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
            preg_match_all("/(?<![a-z])$role[1]([a-z]*)$end(?![a-z])/",self::ROLES,$rest);
            return $rest[1];
        }
        if (preg_match('/\[[a-z-]*$/D',$before)) return [...$some,'name','disabled','name="x"',...array_keys(self::STATES)];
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

    private const ROLES='alert|alertdialog|application|article|banner|blockquote|button|caption|cell|checkbox|code|columnheader|combobox|complementary|'.
        'contentinfo|definition|deletion|dialog|document|emphasis|feed|figure|form|generic|grid|gridcell|group|heading|img|insertion|link|list|listbox|'.
        'listitem|log|main|mark|marquee|math|menu|menubar|menuitem|menuitemcheckbox|menuitemradio|meter|navigation|none|note|option|paragraph|'.
        'presentation|progressbar|radio|radiogroup|region|row|rowgroup|rowheader|scrollbar|search|searchbox|separator|slider|spinbutton|status|strong|'.
        'subscript|superscript|switch|tab|table|tablist|tabpanel|term|textbox|time|timer|toolbar|tooltip|tree|treegrid|treeitem';
    // The states that only some roles have.
    private const STATES=[
        'checked'=>'checkbox|menuitemcheckbox|option|radio|switch|menuitemradio|treeitem',
        'pressed'=>'button',
        'selected'=>'gridcell|option|row|tab|rowheader|columnheader|treeitem',
        'expanded'=>'application|button|checkbox|combobox|gridcell|link|listbox|menuitem|row|rowheader|tab|treeitem|columnheader|menuitemcheckbox|menuitemradio|switch',
        'level'=>'heading|listitem|row|treeitem',
    ];
    // CSS with the pseudo-classes that the engine reads as Playwright does. The browser reads the others
    // here by itself, for both.
    private const CSS=<<<'REGEX'
        (?(DEFINE)
          (?<string> "(?:[^"\\\n\r\f]|\\.)*+" | '(?:[^'\\\n\r\f]|\\.)*+' )
          (?<name> (?:[A-Za-z_]|[^\x00-\x7F]|--|-(?=[A-Za-z_])|\\[^\n\r\f]) (?:[\w-]|[^\x00-\x7F]|\\[^\n\r\f])*+ )
          (?<native> (?i: first-child|last-child|only-child|first-of-type|last-of-type|only-of-type|checked|disabled|enabled|empty|required|optional|
            read-only|read-write|focus|focus-within|focus-visible|hover|active|target|root|link|any-link|visited|indeterminate|placeholder-shown|valid|invalid|
            user-valid|user-invalid|default|in-range|out-of-range|autofill|open|modal | lang\([\w-]+\) | dir\((?:ltr|rtl)\) |
            nth-(?:last-)?of-type\(\s*(?:[0-9n+\ -]+|even|odd)\s*\) |
            nth-(?:last-)?child\(\s*(?:[0-9n+\ -]+|even|odd)(?:\ of\ [\w.\#-]+)?\s*\) ) )
          (?<own> scope|visible | (?:has-text|text|text-is)\(\s*(?&string)\s*\) | text-matches\(\s*(?&string)(?:\s*,\s*(?&string))?\s*\) |
            (?:not|is|where|has)\((?&list)\) | nth-match\((?&list),\s*[1-9]\d*\s*\) )
          (?<simple> [#.](?&name) | \[\s*(?&name)\s*(?:[~|^$*]?=\s*(?:(?&string)|(?&name)|\d+)\s*[isIS]?)?\s*\] | :(?:(?&own)|(?&native))(?![\w(-]) )
          (?<compound> (?:(?&name)|\*)(?&simple)*+ | (?&simple)++ )
          (?<complex> \s*+(?:[>+~]\s*+)?(?&compound)(?:(?:\s*[>+~]\s*|\s+)(?&compound))*+\s*+ )
          (?<list> (?&complex)(?:,(?&complex))*+ )
        )
        REGEX;

    // Whether the direct engine reads a selector, which it does as Playwright.
    public static function reads(string $selector): bool
    {
        [$parts,$quote]=self::split($selector);
        if ($quote!==null || !mb_check_encoding($selector,'UTF-8')) return false;
        $string='(?:"(?:[^"\\\\]|\\\\.)*+"|\'(?:[^\'\\\\]|\\\\.)*+\')';
        // Both engines give an expression to the browser. Quotes and brackets would end a part.
        $expression='\/(?:[^\/\\\\"\'`\[\]\n]|\\\\[\w.$^*+?|(){}\/-])+\/[imsu]*';
        $isExpression=static fn(string $body): bool=>preg_match("/^$expression$/D",$body)===1;
        foreach ($parts as $index=>$part) {
            // The engine's name is read as Playwright reads it.
            $engine=preg_match('/^([a-zA-Z_0-9+:*-]+)\s*=(.*)$/Ds',$part,$named) ? $named[1] : null;
            $body=$named[2] ?? $part;
            $isRead=match(true) {
                $engine==='nth'=>$index>0 && preg_match('/^-?\d+$/D',$body),
                $engine==='visible'=>$index>0 && in_array($body,['true','false'],true),
                in_array($engine,['role','internal:role'],true)=>self::readsRole($body,$string,$expression),
                in_array($engine,['internal:text','internal:label'],true)=>self::json($body,'[is]?')!==null || $isExpression($body),
                in_array($engine,['internal:has-text','internal:has-not-text'],true)=>$index>0 && (self::json($body,'[is]?')!==null || $isExpression($body)),
                in_array($engine,['internal:attr','internal:testid'],true)=>preg_match("/^\\[[A-Za-z][\\w-]*=(?:$string\\s*[is]?|$expression)\\]$/Ds",$body),
                in_array($engine,['internal:has','internal:has-not','internal:and','internal:or','internal:chain'],true)=>
                    $index>0 && ($inner=self::json($body,''))!==null && self::reads($inner),
                in_array($engine,['id','data-testid','data-test-id','data-test'],true)=>preg_match('/^[^\\\\"\'`\n]+$/D',$body),
                $engine==='text','xpath'===$engine=>trim($body)!=='',
                $engine!==null && $engine!=='css'=>false,
                $engine===null && preg_match("/^(?:$string$|\\(*\\/\\/|\\.\\.)/Ds",$body)===1=>true,
                default=>preg_match('/'.self::CSS.'^(?&list)$/xDsu',$body),
            };
            unset($named);
            if (!$isRead) return false;
        }
        return true;
    }

    // A role with names and states, each once.
    private static function readsRole(string $body,string $string,string $expression): bool
    {
        if (!preg_match('/^('.self::ROLES.")((?:\\[(?:(?:name|description)=(?:$string\\s*[is]?|$expression)|[a-z-]+(?:=\\w+)?)\\])*)$/Ds",$body,$role)) return false;
        preg_match_all("/\\[([a-z-]+)(?:=($string|$expression|\\w+))?/s",$role[2],$given,PREG_SET_ORDER);
        if (count(array_unique(array_column($given,1)))<count($given)) return false;
        foreach ($given as $one) {
            [$name,$value]=[$one[1],$one[2] ?? null];
            if (isset(self::STATES[$name]) && !in_array($role[1],explode('|',self::STATES[$name]),true)) return false;
            $isValid=match($name) {
                'name','description'=>$value!==null && in_array($value[0],['"',"'",'/'],true),
                'level'=>preg_match('/^[1-9]$/D',$value ?? ''),
                'checked','pressed'=>in_array($value,[null,'true','false','mixed'],true),
                'selected','expanded','disabled','include-hidden'=>in_array($value,[null,'true','false'],true),
                default=>false,
            };
            if (!$isValid) return false;
        }
        return true;
    }

    // The text of a JSON string with a flag after it, or null.
    private static function json(string $body,string $flag): ?string
    {
        if (!preg_match('/^("(?:[^"\\\\]|\\\\.)*+")'.$flag.'$/Ds',$body,$text)) return null;
        $value=json_decode($text[1]);
        return is_string($value) ? $value : null;
    }
}
