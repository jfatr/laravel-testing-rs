<?php
declare(strict_types=1);

// The compiler evaluates each operand in its own call, in the order PHP would. Read back, one
// PHP line becomes many steps. This pass joins them again: `$this->epic = makeEpic($this->board)`
// is one php!(...), which also crosses the bridge once. A step moves into the next one only when
// nothing else reads its value and PHP still evaluates both in the same order.
final class RustTidy
{
    private const string CALL = '~(?<=^|[\n;{}])([ \t]*)(?:let (\w+) = )?(php|scalar)(_strict)?!\(app, ~';
    private const array LAZY = [T_COALESCE,T_COALESCE_EQUAL,T_BOOLEAN_AND,T_BOOLEAN_OR,T_LOGICAL_AND,T_LOGICAL_OR,T_LOGICAL_XOR,
        T_MATCH,T_NULLSAFE_OBJECT_OPERATOR,T_ISSET,T_EMPTY,T_YIELD,T_YIELD_FROM,T_THROW,T_LIST,T_INCLUDE,T_INCLUDE_ONCE,T_REQUIRE,T_REQUIRE_ONCE];
    // native_check() counts in its first argument.
    private const array REFERENCES = ['compact','extract','func_get_args','func_num_args','get_defined_vars','native_check',
        'data_set','data_fill','data_forget'];
    private const array MATCHERS = ['toBe'=>1,'toBeNull'=>0,'toBeTrue'=>0,'toBeFalse'=>0,'toContain'=>1,'toHaveCount'=>1,'toHaveKey'=>1,
        'toBeEmpty'=>0,'toBeGreaterThan'=>1,'toBeLessThan'=>1,'toBeGreaterThanOrEqual'=>1,'toBeLessThanOrEqual'=>1,'toStartWith'=>1,
        'toEndWith'=>1,'toMatch'=>1,'toBeInstanceOf'=>1,'toEqual'=>1,'toEqualCanonicalizing'=>1,'toBeIn'=>1,'toHaveKeyWith'=>2,'toEqualWithDelta'=>2,
        'toBeNumeric'=>0,'toBeScalar'=>0,'toBeObject'=>0,'toBeIterable'=>0,'toBeDigits'=>0,'toBeAlpha'=>0,'toBeAlphaNumeric'=>0,
        'toBeLowercase'=>0,'toBeUppercase'=>0,'toBeSnakeCase'=>0,'toBeKebabCase'=>0,'toBeCamelCase'=>0,'toBeStudlyCase'=>0,'toBeUuid'=>0,
        'toBeUlid'=>0,'toBeEmail'=>0,'toBeUrl'=>0,'toBeSlug'=>0,'toBeIpAddress'=>0,'toBeMacAddress'=>0,'toBeHostname'=>0,'toBeDomain'=>0,
        'toBeBase64'=>0,'toBeHexadecimal'=>0,'toBeString'=>0,'toBeArray'=>0,'toBeInt'=>0,'toBeBool'=>0,'toBeFloat'=>0,'toBeFalsy'=>0,'toBeTruthy'=>0];
    private const int WIDTH = 100;
    private const int LONGEST = 1600;

    // Text, or a call: {indent, let, op, strict, php, args: name => Rust code or null for `name`}.
    private array $items = [];
    // Per open block: which variables hold the response of a request made in Rust.
    private array $responses = [[]];

    // The short name of a class that the file imports, or null to keep the whole name.
    private static ?Closure $alias = null;

    public static function apply(string $code, ?Closure $alias = null): string
    {
        self::$alias = $alias;
        $mask = RustSource::mask($code);
        preg_match_all('~^(?:pub )?fn \w+\([^\n]*\{$~m',$mask,$functions,PREG_OFFSET_CAPTURE);
        $out = '';
        $at = 0;
        foreach ($functions[0] as [$line,$start]) {
            $end = RustSource::close($mask,$start+strlen($line)-1)+1;
            $out .= substr($code,$at,$start-$at).(new self)->run(substr($code,$start,$end-$start));
            $at = $end;
        }
        return $out.substr($code,$at);
    }

    private function run(string $code): string
    {
        $this->read($code);
        for ($i=count($this->items)-1;$i>=0;--$i) {
            if (is_array($this->items[$i])) $this->literals($this->items[$i]);
        }
        for ($i=count($this->items)-1;$i>=0;--$i) $this->fold($i);
        $this->uris();
        $this->aliases();
        $code = '';
        foreach ($this->items as $item) {
            $code .= is_array($item) ? $this->write($item) : $item;
            $this->scope($item);
        }
        return self::checks($code);
    }

    // `let x = php!(...)?; let actual = x;` names the step once, when nothing else reads x.
    private function aliases(): void
    {
        foreach ($this->items as $i=>$item) {
            $next = $this->items[$i+1] ?? null;
            if (!is_array($item) || $item['let']==='' || !is_string($next) ||
                !preg_match('~\A\s*\blet (\w+) = '.$item['let'].';[ \t]*(?=\n|\z)~',$next,$m)) continue;
            $this->items[$i+1] = substr($next,strlen($m[0]));
            if ($this->reads($i+1,$item['let'])) {
                $this->items[$i+1] = $next;
                continue;
            }
            $this->items[$i]['let'] = $m[1];
        }
    }

    // The text that only a request reads is its address.
    private function uris(): void
    {
        $taken = false;
        foreach ($this->items as $item) $taken = $taken || (is_string($item) ? preg_match('~\blet (?:mut )?uri\b|\buri:~',$item)===1 : $item['let']==='uri');
        foreach ($this->items as $i=>$item) {
            $next = $this->items[$i+1] ?? null;
            if (!is_array($item) || !isset($item['parts']) || $item['let']==='' || !is_string($next)) continue;
            if (preg_match('~\A\s*(?:let \w+ = )?app\.(?:json_api\([^;]*\)\.)?\w+\('.$item['let'].'(?:\.clone\(\))?\)~',$next,$m)===1 &&
                !$taken) {
                $rest = substr($next,strlen($m[0]));
                $this->items[$i+1] = $rest;
                $used = $this->reads($i+1,$item['let']);
                $this->items[$i+1] = $next;
                if ($used) continue;
                $this->items[$i]['let'] = 'uri';
                $this->items[$i+1] = preg_replace('~\('.$item['let'].'(?:\.clone\(\))?\)\z~','(uri)',$m[0]).$rest;
            }
        }
    }

    private function scope(array|string $item): void
    {
        if (is_array($item)) {
            if ($item['let']!=='') $this->responses[array_key_last($this->responses)][$item['let']] = false;
            return;
        }
        preg_match_all('~[{}]|\blet (?:mut )?(\w+)\b( = \1;)?( = app\.(?:get|post|put|patch|delete|json_api)\([^;]*\.(?:await|now\(\));)?|\|(\w+)\|~',RustSource::mask($item),$found,PREG_SET_ORDER);
        foreach ($found as $m) {
            if ($m[0]==='{') $this->responses[] = [];
            elseif ($m[0]==='}') array_pop($this->responses);
            elseif (isset($m[4])) $this->responses[array_key_last($this->responses)][$m[4]] = false;
            elseif (($m[2] ?? '')==='') $this->responses[array_key_last($this->responses)][$m[1]] = isset($m[3]);
        }
        if (!$this->responses) $this->responses = [[]];
    }

    private function isResponse(string $name): bool
    {
        foreach (array_reverse($this->responses) as $block) if (isset($block[$name])) return $block[$name];
        return false;
    }

    private function read(string $code): void
    {
        $mask = RustSource::mask($code);
        for ($at=0;preg_match(self::CALL,$mask,$m,PREG_OFFSET_CAPTURE,$at);) {
            $start = $m[0][1];
            $end = RustSource::close($mask,$start+strlen($m[0][0])-strlen('app, ')-1);
            $parts = RustSource::split(substr($code,$start+strlen($m[0][0]),$end-$start-strlen($m[0][0])));
            $op = $m[3][0]==='scalar' ? trim(array_shift($parts),'"') : null;
            if (substr($mask,$end,3)!==')?;' || ($php=self::text(array_shift($parts)))===null) {
                $this->items[] = substr($code,$at,$end+1-$at);
                $at = $end+1;
                continue;
            }
            $args = [];
            foreach ($parts as $part) {
                if (!preg_match('~\A(\w+)(?:\s*=\s*(.*))?\z~s',$part,$arg)) throw new RuntimeException("Unexpected argument $part");
                $args[$arg[1]] = $arg[2] ?? null;
            }
            if ($start>$at) $this->items[] = substr($code,$at,$start-$at);
            $call = ['indent'=>$m[1][0],'let'=>($m[2][1] ?? -1)>=0 ? $m[2][0] : '','op'=>$op,'strict'=>($m[4][1] ?? -1)>=0,'php'=>$php,'args'=>$args,'whole'=>false];
            if (in_array($op,['concat'],true)) {
                $call['parts'] = array_keys($args);
                $call['php'] = implode('.',array_map(static fn($name)=>'$'.$name,$call['parts']));
                if (count($args)<2 || !in_array($php,['implode("",$args)','($'.implode(' . $',$call['parts']).')'],true)) {
                    $call['php'] = $php;
                    unset($call['parts']);
                }
            }
            // A box holds a variable that the call changes by reference.
            $call['whole'] = preg_match('~\A\(object\)\["value"|\$args\b|\bfunction\b|own \$this~',$call['php'])===1;
            $this->items[] = $call;
            $at = $end+3;
        }
        $this->items[] = substr($code,$at);
    }

    // The text of a Rust string literal, or null for something else.
    private static function text(string $code): ?string
    {
        if (preg_match('~\Ar(#*)"(.*)"\1\z~s',$code,$m)) return $m[2];
        if (!preg_match('~\A"((?:\\\\.|[^"\\\\])*)"\z~s',$code,$m)) return null;
        $known = true;
        $text = preg_replace_callback('~\\\\(?:u\{([0-9a-fA-F]+)\}|x([0-9a-fA-F]{2})|(.))~s',static function ($e) use (&$known) {
            if (($e[1] ?? '')!=='') return mb_chr(hexdec($e[1]));
            if (($e[2] ?? '')!=='') return chr(hexdec($e[2]));
            $plain = ['n'=>"\n",'r'=>"\r",'t'=>"\t",'0'=>"\0",'\\'=>'\\','"'=>'"',"'"=>"'"][$e[3]] ?? null;
            if ($plain===null) $known = false;
            return $plain ?? '';
        },$m[1]);
        return $known ? $text : null;
    }

    // --- PHP ----------------------------------------------------------------

    private static function tokens(string $php): array
    {
        return array_slice(PhpToken::tokenize('<?php '.$php),1);
    }

    // 1 for an opening bracket and -1 for a closing one. The text of a string can look like either.
    public static function turn(PhpToken $t): int
    {
        if ($t->is([T_ENCAPSED_AND_WHITESPACE,T_CONSTANT_ENCAPSED_STRING,T_INLINE_HTML])) return 0;
        return in_array($t->text,['(','[','{','#[','${'],true) ? 1 : (in_array($t->text,[')',']','}'],true) ? -1 : 0);
    }

    // A value written in PHP. Names of Rust variables that it reads are added to $names.
    private static function phpValue(string $code, array &$names): ?string
    {
        if (preg_match('~\A-?\d+\z|\A(?:true|false)\z~',$code)) return $code;
        if ($code==='Null') return 'null';
        if (preg_match('~\Aclass_name\("((?:\w+\\\\\\\\)*\w+)"\)\z~',$code,$m)) {
            $name = str_replace('\\\\','\\',$m[1]);
            return ((self::$alias ? (self::$alias)($name) : null) ?? '\\'.$name).'::class';
        }
        if (preg_match('~\AFloat\(f64::from_bits\(0x([0-9a-f]{16})\)\)\z~',$code,$m)) {
            $float = unpack('E',hex2bin($m[1]))[1];
            return is_finite($float) && !($float===0.0 && $m[1][0]==='8') ? var_export($float,true) : null;
        }
        if (preg_match('~\AFloat\((-?\d+\.\d+(?:E[+-]\d+)?)\)\z~',$code,$m)) return $m[1];
        if (preg_match('~\A&?([a-z_]\w*)(?:\.clone\(\))?\z~',$code,$m)) {
            $names[$m[1]] = null;
            return '$'.$m[1];
        }
        if (preg_match('~\A(?:r#*)?"~',$code)) {
            $text = self::text($code);
            if ($text===null || strlen($text)>240 || preg_match('~[\x00-\x1f\x7f]~',$text) || !mb_check_encoding($text,'UTF-8')) return null;
            return "'".preg_replace("~\\\\(?=\\\\|'|\\z)|'~",'\\\\$0',$text)."'";
        }
        if (!preg_match('~\A(list|array)!\[(.*)\]\z~s',$code,$m)) return null;
        $items = [];
        foreach (RustSource::split($m[2]) as $item) {
            if ($m[1]==='array') {
                $at = strpos(RustSource::mask($item),' => ');
                if ($at===false || ($key=self::phpValue(substr($item,0,$at),$names))===null) return null;
                $item = substr($item,$at+4);
            }
            if (($value=self::phpValue($item,$names))===null) return null;
            $items[] = ($m[1]==='array' ? "$key => " : '').$value;
        }
        return '['.implode(', ',$items).']';
    }

    // Literal arguments go where the snippet reads them.
    private function literals(array &$call): void
    {
        if ($call['whole']) return;
        foreach ($call['args'] as $name=>$code) {
            if ($code===null || isset($call['parts']) || $call['op']!==null) continue;
            $names = [];
            $value = self::phpValue($code,$names);
            if ($value===null || strlen($value)+strlen($call['php'])>self::LONGEST) continue;
            // A name of the snippet that means another variable.
            foreach ($names as $used=>$_) if (array_key_exists($used,$call['args']) && ($used===$name || $call['args'][$used]!==null)) continue 2;
            if (($php=self::put($call['php'],(string)$name,$value,false))===null) continue;
            $call['php'] = $php;
            unset($call['args'][$name]);
            $call['args'] += $names;
        }
    }

    private static function plain(string $php): bool
    {
        return preg_match('~\A(?:\'(?:\\\\.|[^\'\\\\])*\'|\d+(?:\.\d+)?|\$\w+(?:->\w+)*|\\\\?[A-Za-z][\w\\\\]*::\w+(?:->\w+)*|null|true|false)\z~',$php)===1;
    }

    // $a->b()->c or f(): another member can follow without parentheses.
    private static function chain(string $php): bool
    {
        $depth = 0;
        foreach (self::tokens($php) as $t) {
            if (self::turn($t)<0) --$depth;
            elseif (self::turn($t)>0) ++$depth;
            elseif (!$depth && !$t->is([T_VARIABLE,T_STRING,T_NAME_FULLY_QUALIFIED,T_OBJECT_OPERATOR,T_DOUBLE_COLON])) return false;
        }
        return !str_starts_with($php,'(') && !str_starts_with($php,'[');
    }

    private static function constant(string $php): bool
    {
        return preg_match('~\A(?:\$this|\\\\?[A-Za-z][\w\\\\]*::[A-Za-z]\w*(?:->(?:value|name))?)\z~',$php)===1;
    }

    // $php with $value in place of $name, or null when that could change what it does.
    private static function put(string $php, string $name, string $value, bool $evaluated): ?string
    {
        $tokens = self::tokens($php);
        $found = [];
        $lazy = false;
        foreach ($tokens as $i=>$t) {
            // Inside a string, braces and quotes would be needed.
            if ($t->text==='"' || $t->is([T_ENCAPSED_AND_WHITESPACE,T_START_HEREDOC])) return null;
            if ($t->is(self::LAZY) || $t->text==='?') $lazy = true;
            if ($t->is([T_STRING,T_NAME_FULLY_QUALIFIED,T_NAME_QUALIFIED]) && self::next($tokens,$i)==='(') {
                $previous = self::previous($tokens,$i);
                if (in_array($previous,['->','?->','::','new'],true)) continue;
                if (self::byReference(ltrim($t->text,'\\'))) return null;
            }
            if ($t->is(T_VARIABLE) && $t->text==='$'.$name) $found[] = $i;
        }
        $constant = !$evaluated || self::constant($value);
        if (!$found || (count($found)>1 && !$constant) || ($lazy && !$constant)) return null;
        foreach ($tokens as $i=>$t) if ($t->is([T_FN,T_FUNCTION])) {
            // Only the type check (static fn(User $v) => $v)($value) is a closure that runs at once.
            if (!preg_match('~\A\(static fn\([^()$]+\$v\) => \$v\)\(~',$php) || $i>4 || $name==='v') return null;
        }
        if (substr_count($php,'fn(')>1) return null;
        $first = $found[0];
        if (!$constant) {
            $before = '';
            for ($i=0;$i<$first;++$i) $before .= $tokens[$i]->text;
            $before = preg_replace('~\A\(static fn\([^()$]+\$v\) => \$v\)\(~','(',$before);
            $before = preg_replace('~\A\(?\$\w+->\w+ = ~','',$before);
            // A finished call before this operand would now run earlier than it.
            if (str_contains($before,')')) return null;
            // And a call in this operand could change a property that is now read first.
            $reads = preg_match('~\A\$\w+(?:->\w+)*\z~',$value)===1;
            $before = preg_replace('~(?:\$\w+->|[\w\\\\]+::|new [\w\\\\]+)\w*\(~','',$before);
            if (!$reads && preg_match('~->|::~',$before)) return null;
        }
        $text = '';
        foreach ($tokens as $i=>$t) {
            if (!in_array($i,$found,true)) { $text .= $t->text; continue; }
            $before = self::previous($tokens,$i);
            $after = self::next($tokens,$i);
            $alone = in_array($before,['','(','[',',','=>','='],true) && in_array($after,['',')',']',','],true);
            // `=` as the first operand of a chain would assign to it.
            if (in_array($after,['=','+=','-=','.=','++','--'],true) || in_array($before,['++','--','&'],true)) return null;
            if ($before==='...' ) $alone = in_array($after,['',')',']',','],true);
            if ($before==='new' || $after==='::') { if ($value[0]!=='$') return null; }
            if ($before==='->' || $before==='{' || $before==='$') return null;
            $dot = ($before==='.' || $after==='.') && in_array($before,['.','','(','[',',','=>','='],true) && in_array($after,['.','',')',']',',','=>'],true);
            if ($dot && preg_match('~\A\(string\)(.*)\z~s',$value,$cast) && self::plain($cast[1])) { $text .= $cast[1]; continue; }
            $literal = preg_match('~\A[\'\d]~',$value)===1;
            if ($literal && $after==='->') return null;
            $text .= $alone || $after==='->' && self::chain($value) || self::plain($value) && !(ctype_digit($value[0]) && $dot) ? $value : "($value)";
        }
        return $text;
    }

    private static function next(array $tokens, int $i): string
    {
        for (++$i;isset($tokens[$i]);++$i) if (!$tokens[$i]->isIgnorable()) return $tokens[$i]->text;
        return '';
    }

    private static function previous(array $tokens, int $i): string
    {
        for (--$i;$i>=0;--$i) if (!$tokens[$i]->isIgnorable()) return strtolower($tokens[$i]->text);
        return '';
    }

    public static function byReference(string $function): bool
    {
        static $known = [];
        return $known[$function] ??= in_array(strtolower($function),self::REFERENCES,true) || function_exists($function) &&
            (bool)array_filter((new ReflectionFunction($function))->getParameters(),static fn($p)=>$p->isPassedByReference());
    }

    // --- Steps --------------------------------------------------------------

    private function fold(int $i): void
    {
        $inner = $this->items[$i];
        if (!is_array($inner) || $inner['let']==='' || $inner['whole'] || !isset($this->items[$i])) return;
        for ($j=$i+1;isset($this->items[$j]) && is_string($this->items[$j]) && trim($this->items[$j])==='';++$j);
        $outer = $this->items[$j] ?? null;
        $name = $inner['let'];
        if (!is_array($outer) || $outer['whole'] || $outer['strict']!==$inner['strict'] || !array_key_exists($name,$outer['args']) || $outer['args'][$name]!==null) return;
        foreach ($outer['args'] as $other=>$code) if ($code!==null && preg_match('~\b'.$name.'\b~',$code)) return;
        // The steps before this one are still to come, so their values are plain names here.
        if (isset($outer['parts']) && !in_array($inner['op'],['string','cast_string'],true)) {
            if ($inner['op']!==null && !isset($inner['parts']) || strlen($inner['php'])>self::WIDTH || $outer['let']!==$name && $this->reads($j+1,$name)) return;
            // The values before this one are evaluated first, so they must be plain.
            foreach ($outer['parts'] as $part) {
                if ($part===$name) break;
                if (str_contains($outer['args'][$part] ?? '','!(')) return;
            }
            $outer['indent'] = $inner['indent'];
            if (isset($inner['parts'])) {
                // Text in text is one text.
                unset($outer['args'][$name]);
                $parts = [];
                foreach ($inner['parts'] as $part) {
                    for ($new=$part,$n=1;array_key_exists($new,$outer['args']);$new='part'.$n++);
                    $outer['args'][$new] = $inner['args'][$part] ?? ($new===$part ? null : "&$part");
                    $parts[] = $new;
                }
                array_splice($outer['parts'],array_search($name,$outer['parts'],true),1,$parts);
                $outer['php'] = implode('.',array_map(static fn($part)=>'$'.$part,$outer['parts']));
            } else $outer['args'][$name] = substr($this->write(['let'=>'','indent'=>''] + $inner),0,-1);
            $this->join($i,$j,$outer);
            return;
        }
        if ($outer['op']!==null && !isset($outer['parts'])) return;
        if ($outer['let']!==$name && $this->reads($j+1,$name)) return;
        if (isset($inner['parts'])) $this->quoted($inner);
        if (isset($outer['parts']) && ($inner['php']!=='(string)$'.array_key_first($inner['args']) || count($inner['args'])!==1)) return;
        // An argument of the inner step keeps its name unless the outer one uses it for something else.
        unset($outer['args'][$name]);
        $php = $inner['php'];
        $args = $inner['args'];
        foreach ($args as $arg=>$code) {
            if (!array_key_exists($arg,$outer['args']) || ($code===null && $outer['args'][$arg]===null)) continue;
            $n = 1;
            do $new = 'arg'.$n++; while (array_key_exists($new,$outer['args']) || array_key_exists($new,$args) || str_contains($outer['php'].$php,'$'.$new));
            $php = preg_replace('~\$'.$arg.'\b~','$'.$new,$php);
            $args[$new] = $code ?? '&'.$arg;
            unset($args[$arg]);
        }
        if (isset($outer['parts'])) {
            $arg = array_key_first($args);
            if (array_key_exists($arg,$outer['args'])) return;
            $parts = $outer['parts'];
            $parts[array_search($name,$parts,true)] = $arg;
            $outer['parts'] = $parts;
            $outer['php'] = implode('.',array_map(static fn($part)=>'$'.$part,$parts));
        } else {
            if (strlen($php)+strlen($outer['php'])>self::LONGEST) return;
            if (($joined=self::put($outer['php'],$name,$php,true))===null) return;
            $outer['php'] = $joined;
        }
        $outer['args'] += $args;
        $outer['indent'] = $inner['indent'];
        $this->join($i,$j,$outer);
    }

    private function join(int $i, int $j, array $call): void
    {
        array_splice($this->items,$i,$j-$i+1,[$call]);
    }

    // A concatenation that moves into PHP takes its literals with it.
    private function quoted(array &$call): void
    {
        unset($call['parts']);
        $call['op'] = null;
        $this->literals($call);
    }

    private function reads(int $from, string $name): bool
    {
        $depth = 0;
        for ($i=$from;isset($this->items[$i]);++$i) {
            $item = $this->items[$i];
            if (is_array($item)) {
                foreach ($item['args'] as $arg=>$code) if (preg_match('~\b'.$name.'\b~',$code ?? (string)$arg)) return true;
                if ($item['let']===$name && $depth===0) return false;
                continue;
            }
            if (str_contains($item,'{'.$name)) return true;
            if (($read=self::readsLater(RustSource::mask($item),$name,$depth))!==null) return $read;
        }
        return false;
    }

    private function write(array $call): string
    {
        $head = $call['indent'].($call['let']==='' ? '' : "let $call[let] = ");
        if (isset($call['parts'])) {
            $format = '';
            $values = [];
            foreach ($call['parts'] as $part) {
                $code = $call['args'][$part];
                $text = $code===null ? null : (preg_match('~\A-?\d+\z~',$code) ? $code : (preg_match('~\A(?:r#*)?"~',$code) ? self::text($code) : null));
                if ($text!==null && !preg_match('~[\x00-\x1f\x7f]~',$text)) $format .= strtr($text,['{'=>'{{','}'=>'}}']);
                else { $format .= '{}'; $values[] = $code ?? "&$part"; }
            }
            return $head.'text!(app, '.RustSource::literal($format).implode('',array_map(static fn($v)=>", $v",$values)).')?;';
        }
        if (count($call['args'])===1 && $call['op']===null && $this->isResponse($name=array_key_first($call['args'])) && $call['args'][$name]===null &&
            preg_match('~\A\$'.$name."->json\('([^'\\\\]*)'\)\z~",$call['php'],$path)) return $head."$name.json_path(".RustSource::literal($path[1]).');';
        $args = '';
        foreach ($call['args'] as $name=>$code) $args .= ', '.($code===null ? $name : "$name = $code");
        return $head.($call['op']===null ? 'php' : 'scalar').($call['strict'] ? '_strict' : '').'!(app, '.
            ($call['op']===null ? '' : "\"$call[op]\", ").RustSource::literal($call['op']===null && !$call['whole'] ? self::lines(self::bare($call['php'])) : $call['php']).$args.')?;';
    }

    // Parentheses around a whole operand say nothing.
    private static function bare(string $php): string
    {
        do {
            $tokens = self::tokens($php);
            $open = [];
            $drop = null;
            foreach ($tokens as $i=>$t) {
                if (self::turn($t)>0) $open[] = $i;
                elseif (self::turn($t)<0) {
                    $start = array_pop($open) ?? throw new RuntimeException("Unbalanced PHP: $php");
                    if ($t->text===')' && in_array(self::previous($tokens,$start),['','(','[',',','=>','='],true) &&
                        in_array(self::next($tokens,$i),['',')',']',',','=>'],true) && self::next($tokens,$start)!==')') $drop = [$start,$i];
                }
                if ($drop) break;
            }
            if (!$drop) return $php;
            unset($tokens[$drop[0]],$tokens[$drop[1]]);
            $php = implode('',array_map(static fn($t)=>$t->text,$tokens));
        } while (true);
    }

    // One element per line for the arrays of a long step.
    private static function lines(string $php): string
    {
        return str_replace("\n","\n        ",self::broken($php));
    }

    private static function broken(string $php): string
    {
        if (strlen($php)<=self::WIDTH || str_contains($php,"\n")) return $php; // A line break can be part of a string.
        $tokens = self::tokens($php);
        $break = $closed = $stack = [];
        foreach ($tokens as $i=>$t) {
            if ($t->text==='[' && self::turn($t)) $stack[] = [$i,0];
            elseif (self::turn($t)>0) $stack[] = [-1,0];
            elseif (self::turn($t)<0) {
                $open = array_pop($stack);
                if ($t->text===']' && $open[0]>=0) $closed[$open[0]] = $i;
            }
        }
        foreach ($closed as $open=>$end) {
            if (!in_array(self::previous($tokens,$open),['','(','[',',','=>','=','...'],true) || $end===$open+1) continue;
            $length = 0;
            for ($i=$open;$i<=$end;++$i) $length += strlen($tokens[$i]->text);
            if ($length>60) $break[$open] = $end;
        }
        if (!$break) return $php;
        $ends = array_flip($break);
        $text = '';
        $levels = [];
        $space = false;
        foreach ($tokens as $i=>$t) {
            if ($space && $t->is(T_WHITESPACE)) { $space = false; continue; }
            $space = false;
            if (isset($ends[$i])) {
                array_pop($levels);
                $text .= (str_ends_with(rtrim($text),',') ? '' : ',')."\n".str_repeat('    ',count(array_filter($levels))).$t->text;
                continue;
            }
            if (self::turn($t)<0) array_pop($levels);
            $text .= $t->text;
            if (self::turn($t)>0) $levels[] = isset($break[$i]);
            if (isset($break[$i]) || $t->text===',' && end($levels)===true) {
                $text .= "\n".str_repeat('    ',count(array_filter($levels)));
                $space = true;
            }
        }
        return $text;
    }

    // --- Checks -------------------------------------------------------------

    // let actual_0 = x; checks.record(1); assert!(actual_0.check("toBe", &y)?, "...") is
    // checks.expect(x).to_be(y)?.
    private static function checks(string $code): string
    {
        $mask = RustSource::mask($code);
        $edits = [];
        $at = 0;
        while (preg_match('~\b(_?checks)\.record\(([12])\);\s*assert!\((!?)(\w+)\.(?:check|holds)\(~',$mask,$m,PREG_OFFSET_CAPTURE,$at)) {
            $start = $m[0][1];
            $open = $start+strlen($m[0][0])-1;
            $at = $open;
            $close = RustSource::close($mask,$open);
            $end = RustSource::close($mask,strpos($mask,'assert!(',$start)+7);
            [$matcher,$want] = RustSource::split(substr($code,$open+1,$close-$open-1))+[1=>''];
            $matcher = trim($matcher,'"');
            if (substr($mask,$close,2)!==')?' || $mask[$end+1]!==';' || !isset(self::MATCHERS[$matcher]) || $want==='') continue;
            if (($m[2][0]==='2')!==str_ends_with($matcher,'OrEqual')) continue;
            $name = $m[4][0];
            $want = preg_replace('~\A&~','',$want);
            if (preg_match('~\A(\w+)\.clone\(\)\z~',$want,$clone)) $want = $clone[1];
            $value = match (true) {
                self::MATCHERS[$matcher]===0 => '',
                self::MATCHERS[$matcher]===2 => preg_match('~\Alist!\[(.*)\]\z~s',$want,$v)===1 && count($pair=RustSource::split($v[1]))===2 ? implode(', ',$pair) : null,
                preg_match('~\Atext\(("(?:\\\\.|[^"\\\\])*"|r(#*)".*?"\2)\)\z~s',$want,$v)===1 => $v[1],
                preg_match('~\A(?:Int|Bool)\((-?\d+|true|false)\)\z~',$want,$v)===1 => $v[1],
                preg_match('~\A[a-z_]\w*\z~',$want)===1 => '&'.$want,
                default => $want,
            };
            if ($value===null) continue;
            $later = substr($mask,$end);
            $from = $start;
            $subject = '&'.$name;
            // Take in the value that the check waits for, and then its subject.
            $before = substr($mask,0,$from);
            if ($value==="&$want" && preg_match('~(?<=[;{}\n])[ \t]*let '.$want.' = (php(?:_strict)?!\([^;]*\)\?|\w+\.json_path\([^;]*\));\s*\z~',$before,$let,PREG_OFFSET_CAPTURE) &&
                !self::readsLater($later,$want)) {
                $value = substr($code,$let[1][1],strlen($let[1][0]));
                $from = $let[0][1];
                $before = substr($mask,0,$from);
            }
            if (preg_match('~(?<=[;{}\n])[ \t]*let '.$name.' = ([^;]*);\s*\z~',$before,$let,PREG_OFFSET_CAPTURE) && !self::readsLater($later,$name) &&
                !preg_match('~\b'.$name.'\b~',$value)) {
                $subject = substr($code,$let[1][1],strlen($let[1][0]));
                $from = $let[0][1];
                $before = substr($mask,0,$from);
                if (preg_match('~\A(\w+)(?:\.clone\(\))?\z~',$subject,$alias)) {
                    $subject = '&'.$alias[1];
                    if (preg_match('~(?<=[;{}\n])[ \t]*let '.$alias[1].' = ((?:php(?:_strict)?|scalar(?:_strict)?|text)!\([^;]*\)\?|\w+\.json_path\([^;]*\));\s*\z~',$before,$let,PREG_OFFSET_CAPTURE) &&
                        !self::readsLater($later,$alias[1]) && !preg_match('~\b'.$alias[1].'\b~',RustSource::mask($value))) {
                        $subject = substr($code,$let[1][1],strlen($let[1][0]));
                        $from = $let[0][1];
                    }
                } else $subject = RustSource::plainValue($subject);
            }
            $method = strtolower(preg_replace('~(?<!^)[A-Z]~','_$0',$matcher));
            while ($from>0 && strpbrk($code[$from-1]," \t")) --$from;
            $edits[] = [$from,$end+2-$from,(substr($code,$from-1,1)==="\n" ? '' : "\n")."{$m[1][0]}.expect($subject)".($m[3][0]==='!' ? '.not()' : '').".$method($value)?;"];
        }
        foreach (array_reverse($edits) as [$from,$length,$text]) $code = substr_replace($code,$text,$from,$length);
        return $code;
    }

    // Whether the code reads the variable before its block ends or a new one takes the name; null when it does not say.
    private static function readsLater(string $mask, string $name, int &$depth = 0): ?bool
    {
        if (!preg_match_all('~[{}]|(let (?:mut )?)?\b'.$name.'\b~',$mask,$found,PREG_SET_ORDER|PREG_OFFSET_CAPTURE)) return null;
        foreach ($found as $m) {
            if ($m[0][0]==='{') ++$depth;
            elseif ($m[0][0]==='}') { if (--$depth<0) return false; }
            elseif (($m[1][0] ?? '')!=='') {
                // The new value may still read the old one.
                $from = $m[0][1]+strlen($m[0][0]);
                $end = strpos($mask,';',$from);
                if ($end===false || preg_match('~\b'.$name.'\b~',substr($mask,$from,$end-$from))) return true;
                if ($depth===0) return false;
            } else return true;
        }
        return null;
    }
}
