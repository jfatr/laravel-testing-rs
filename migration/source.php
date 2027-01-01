<?php
declare(strict_types=1);

require_once __DIR__.'/unit.php';
require_once __DIR__.'/unit/tidy.php';
require_once __DIR__.'/unit/native-steps.php';
require_once __DIR__.'/unit/closures.php';

// Writes one readable Rust file per Pest file. The PHP that each step runs stays
// next to it, as php!(app, "$issue->update($arg1)", issue, arg1 = array!["title" => "X"]).
// `cargo laravel-test suite` collects those snippets into PHP files when it builds.
final class RustSource
{
    public const string PHP_FUNCTIONS = '// PHP functions of the test file that the steps above call.';
    // Strings and comments first, so that nothing inside them looks like code.
    private const string TOKENS = '~r(#*)".*?"\1|"(?:\\\\.|[^"\\\\])*"|//[^\n]*|/\*.*?\*/|\'(?:\\\\.[^\']*|[^\'\\\\])\'~s';
    private const array RESERVED = ['self','static','parent','string','int','float','bool','null','iterable','void','never',
        'mixed','object','false','true','list','array','callable','function','class','match','enum','fn','new','readonly'];
    private array $bindings = [[],[]];
    private array $uses = [];
    private array $aliases = [];
    private array $taken = [];
    private static ?array $adapterFunctions = null;

    public function __construct(private string $code, string $bindings, string $strict, private ?Closure $enumName = null, private ?Closure $isEnumCase = null)
    {
        $items = [];
        foreach ([$bindings,$strict] as $mode=>$php) $items[$mode] = $php==='' ? '' : $this->read($php,$mode);
        $this->items = $items;
    }
    private array $items;
    private array $natives = [];
    private array $models = [];
    public array $enums = []; // PHP class => Rust name

    // The match arms by id, and the functions after them.
    private function read(string $php, int $mode): string
    {
        $fn = $mode ? 'invokeStrict' : 'invokeService';
        $sensitive = preg_quote('#[\SensitiveParameter]','~');
        if (!preg_match("~\\A<\\?php\\ndeclare\\(strict_types=$mode\\);\\n(.*?)(?:namespace PestRustUnit(?:;| \\{))\\n((?:require[^\\n]*\\n)*)function $fn\\(int \\\$id,$sensitive array \\\$args\\): mixed \\{\\n    return (?:inTest\\(static fn\\(int \\\$id,$sensitive array \\\$args\\): mixed => )?match \\(\\\$id\\) \\{\\n~s",$php,$m)) {
            throw new RuntimeException('Unexpected bindings file');
        }
        $rest = substr($php,strlen($m[0]));
        $end = preg_match('~^        default => [^\n]*\n    \}(?:\)\(\$id,\$args\))?;\n\}\n~m',$rest,$last,PREG_OFFSET_CAPTURE) ? $last[0] : throw new RuntimeException('Unexpected bindings');
        $arms = substr($rest,0,$end[1]);
        // An arm can span lines; every arm starts with its id at this indentation.
        $parts = preg_split('~^        (\d+) => ~m',$arms,-1,PREG_SPLIT_DELIM_CAPTURE);
        for ($i=1;$i<count($parts);$i+=2) $this->bindings[$mode][(int)$parts[$i]] = preg_replace('~,\n\z~','',$parts[$i+1]);
        $items = substr($rest,$end[1]+strlen($end[0]));
        $loaders = trim($m[1]);
        if ($loaders!=='') $items = preg_replace('~\}\n\z~','',$items);
        $items = trim($items);
        // A name with the hash of its body is the same in every file that uses it.
        if ($items!=='') {
            foreach (preg_split('~^(?=function native_)~m',$items,-1,PREG_SPLIT_NO_EMPTY) as $function) {
                if (preg_match('~^function (native_(\w+?)_\d+)\(~',$function,$name)) {
                    $this->natives[$name[1]] = $name[2].'_'.substr(hash('sha256',$mode.$function),0,8);
                }
            }
        }
        return ($loaders==='' ? '' : "//loaders\n$loaders\n//functions\n").$items;
    }

    // The PHP of each step: strict or not => id => code.
    public function steps(): array
    {
        return $this->bindings;
    }

    private function rename(string $php): string
    {
        return $this->natives ? preg_replace_callback('~\bnative_\w+~',fn($m)=>$this->natives[$m[0]] ?? $m[0],$php) : $php;
    }

    // --- Rust -------------------------------------------------------------

    public static function mask(string $code): string
    {
        return preg_replace_callback(self::TOKENS,static fn($m)=>str_repeat('_',strlen($m[0])),$code);
    }

    public static function close(string $mask, int $open): int
    {
        // strcspn finds the next bracket much sooner than a loop over the bytes.
        for ($depth=0,$i=$open,$n=strlen($mask);($i += strcspn($mask,'([{)]}',$i))<$n;++$i) {
            if (str_contains('([{',$mask[$i])) ++$depth;
            elseif (--$depth===0) return $i;
        }
        throw new RuntimeException('Unbalanced Rust code');
    }

    public static function split(string $code): array
    {
        $mask = self::mask($code);
        $parts = [];
        for ($depth=$from=$i=0,$n=strlen($mask);($i += strcspn($mask,'([{)]},',$i))<$n;++$i) {
            if (str_contains('([{',$mask[$i])) ++$depth;
            elseif ($mask[$i]!==',') --$depth;
            elseif (!$depth) {
                $parts[] = trim(substr($code,$from,$i-$from));
                $from = $i+1;
            }
        }
        if (trim(substr($code,$from))!=='') $parts[] = trim(substr($code,$from));
        return $parts;
    }

    private function transform(string $code): string
    {
        $mask = self::mask($code);
        $out = '';
        $at = 0;
        while (preg_match('~\bapp\.(call|scalar)\(|\b(arg|json_arg|app_enum)!\(|\bArray\(vec!\[~',$mask,$m,PREG_OFFSET_CAPTURE,$at)) {
            $start = $m[0][1];
            $open = strpos($mask,'(',$start);
            $end = self::close($mask,$open);
            $inner = substr($code,$open+1,$end-$open-1);
            $new = match (true) {
                ($m[1][1] ?? -1)>=0 => $this->call($m[1][0],$inner),
                ($m[2][1] ?? -1)<0 => $this->arrayOf($inner),
                $m[2][0]==='arg' => $this->value($inner),
                $m[2][0]==='app_enum' => $this->enumCase($inner),
                default => $this->json($inner) ?? $this->value($inner),
            };
            $out .= substr($code,$at,$start-$at).($new ?? substr($code,$start,$open+1-$start).$this->transform($inner).')');
            $at = $end+1;
        }
        return $out.substr($code,$at);
    }

    private static function vec(string $code): ?array
    {
        if (!str_starts_with($code,'vec![')) return null;
        return self::close(self::mask($code),4)===strlen($code)-1 ? self::split(substr($code,5,-1)) : null;
    }

    private function arrayOf(string $inner): ?string
    {
        $pairs = self::vec(trim($inner));
        if ($pairs===null) return null;
        $keys = $values = [];
        foreach ($pairs as $pair) {
            if (!str_starts_with($pair,'(') || self::close(self::mask($pair),0)!==strlen($pair)-1) return null;
            $pair = self::split(substr($pair,1,-1));
            if (count($pair)!==2) return null;
            [$keys[],$values[]] = $pair;
        }
        $list = $keys===array_map(static fn($i)=>"Int($i)",array_keys($keys));
        $values = array_map($this->value(...),$values);
        if ($list) return 'list!['.implode(', ',$values).']';
        return 'array!['.implode(', ',array_map(fn($k,$v)=>$this->value($k)." => $v",$keys,$values)).']';
    }

    // The body of json!(...), or null for an array that JSON cannot write.
    private function json(string $code): ?string
    {
        $body = $this->jsonBody($code);
        return $body===null ? null : "json!($body)";
    }

    private function jsonBody(string $code): ?string
    {
        if (!preg_match('~\AArray\((vec!\[.*\])\)\z~s',$code,$m) || ($pairs=self::vec($m[1]))===null) return null;
        $keys = $values = [];
        foreach ($pairs as $pair) {
            $pair = self::split(substr($pair,1,-1));
            if (count($pair)!==2) return null;
            $keys[] = $pair[0];
            $value = $pair[1]==='Null' ? 'null' : ($this->jsonBody($pair[1]) ?? $this->value($pair[1]));
            // A macro takes one token tree: a literal, a name, a list or an object.
            $values[] = preg_match('~\A(?:[a-z_]\w*|\d+|"(?:\\\\.|[^"\\\\])*"|r(#*)".*?"\1|[\[{].*[\]}])\z~s',$value) ? $value
                : (preg_match('~\A&([a-z_]\w*)\z~',$value,$name) ? $name[1] : "($value)");
        }
        if ($keys===array_map(static fn($i)=>"Int($i)",array_keys($keys))) return '['.implode(', ',$values).']';
        foreach ($keys as $i=>$key) {
            if (!str_starts_with($key,'text(')) return null;
            $keys[$i] = $this->value($key);
            if ($keys[$i]===$key) return null;
        }
        return '{ '.implode(', ',array_map(static fn($k,$v)=>"$k: $v",$keys,$values)).' }';
    }

    // The short name of a class in this file, with its parents' when an enum or another class has it.
    private function classItem(string $class): string
    {
        $runtime = self::rustItems();
        $parts = explode('\\',$class);
        for ($name='',$i=count($parts)-1;$i>=0;--$i) {
            $name = $parts[$i].$name;
            if (!isset($runtime[$name]) && !in_array($name,$this->models,true) && !in_array($name,$this->enums,true)) return $this->models[$class] = $name;
        }
        return $this->models[$class] = $name.'Class';
    }

    private function enumItem(string $class): string
    {
        $runtime = self::rustItems();
        $this->enums[$class] = $name = ($this->enumName)($class);
        // A model or an item of the runtime can have the name already.
        return isset($runtime[$name]) ? "enums::$name" : $name;
    }

    private static function rustItems(): array
    {
        static $items = null;
        if ($items!==null) return $items;
        $code = '';
        foreach (['runtime','testing','batch'] as $file) $code .= file_get_contents(__DIR__."/unit/$file.rs");
        preg_match_all('~\b[A-Z]\w*\b~',self::mask($code),$names);
        return $items = array_fill_keys([...$names[0],'Option','Some','None','Ok','Err','Vec','String','Box','Default','Iterator','Drop','Clone','Copy'],true);
    }

    // A test finishes the steps of a request or a model at once with now(); a closure waits for them,
    // so an error reaches its caller. Neither is asynchronous: an async function costs rustc far more.
    private static function awaits(string $code): string
    {
        $mask = self::mask($code);
        preg_match_all('~^(?:pub )?fn (\w+)\([^\n]*\{$~m',$mask,$functions,PREG_OFFSET_CAPTURE);
        $edits = [];
        foreach ($functions[0] as $i=>[$line,$start]) {
            $open = $start+strlen($line)-1;
            $end = self::close($mask,$open);
            $body = substr($mask,$open,$end-$open);
            $direct = str_starts_with($line,'pub ') || str_starts_with($functions[1][$i][0],'setup_');
            preg_match_all('~\|[^|\n]*\|\s*(?:->[^{;]+)?\{~',$body,$closures,PREG_OFFSET_CAPTURE);
            $inside = $direct ? [] : [[-1,strlen($body)]];
            foreach ($closures[0] as [$text,$at]) $inside[] = [$at,self::close($body,$at+strlen($text)-1)];
            preg_match_all('~\.await\b(\??)~',$body,$waits,PREG_OFFSET_CAPTURE);
            foreach ($waits[0] as $n=>[$text,$at]) {
                $closed = array_filter($inside,static fn($range)=>$at>$range[0] && $at<$range[1]);
                $edits[$open+$at] = [strlen($text),$closed ? '.wait()?' : '.now()'.$waits[1][$n][0]];
            }
        }
        krsort($edits);
        foreach ($edits as $at=>[$length,$text]) $code = substr_replace($code,$text,$at,$length);
        // A response that only its checks read needs no name.
        return preg_replace_callback('~let (\w+) = (app\.(?:get|post|put|patch|delete|json_api)\([^;]*\.now\(\));\n\s*\1(\.assert_[^\n]*;)\n(?=(.*?)(?:^\}$|\z))~ms',
            static fn($m)=>preg_match('~\b'.$m[1].'\b~',self::mask($m[3].$m[4])) ? $m[0] : $m[2].$m[3]."\n",$code);
    }

    // A value where the macro converts: text("a") is "a", Int(3) is 3, x.clone() is &x.
    private function value(string $code): string
    {
        if (preg_match('~\Atext\(("(?:\\\\.|[^"\\\\])*"|r(#*)".*?"\2)\)\z~s',$code,$m)) return $m[1];
        if (preg_match('~\AInt\((-?\d+)\)\z~',$code,$m)) return $m[1];
        if (preg_match('~\ABool\((true|false)\)\z~',$code,$m)) return $m[1];
        if (preg_match('~\A([a-z_]\w*)\.clone\(\)\z~',$code,$m)) return '&'.$m[1];
        if (preg_match('~\AValue::from\((app_enum!\([^()]*\))\)\z~',$code,$m)) return $this->transform($m[1]);
        return $this->transform($code);
    }

    private function enumCase(string $inner): string
    {
        [$class,$case,$read] = self::split($inner);
        return $this->enumItem(str_replace('::','\\',trim($class,'"')))."::$case.$read()";
    }

    // The rows of a dataset run the same test: write it once, with the row's values as parameters.
    private function datasets(string $code): string
    {
        if (!preg_match_all('~^// ([^\n]*?) with data set ("[^\n]*) (\([\w.-]+:\d+\))\n((?:#[^\n]*\n)*)pub fn (\w+)\(\) -> Result<\(\)> \{\n~m',$code,$tests,PREG_SET_ORDER|PREG_OFFSET_CAPTURE)) return $code;
        $groups = [];
        $mask = self::mask($code);
        foreach ($tests as $test) {
            [$whole,$label,$row,$line,$attributes,$name] = array_column($test,0);
            $from = $test[0][1]+strlen($whole);
            $inner = substr($code,$from,self::close($mask,$from-2)+2-$from);
            if (!preg_match('~\A.*?^    let setup_checks = [^\n]*\n~ms',$inner,$head)) continue;
            $whole .= $inner;
            $start = $head[0];
            $body = substr($inner,strlen($start));
            $values = [];
            // Only values written in the source: nothing that PHP has to run.
            while (preg_match('~\A\s*let (mut )?(\w+) = ((?:text|Int|Bool|Float)\(|Value::from\((?:enums::)?[A-Z]\w*::\w+\.|Null;|(?:list|array)!\[)~',$body,$m)) {
                $end = strpos(self::mask($body),';');
                $value = substr($body,strpos($body,' = ')+3,$end-strpos($body,' = ')-3);
                if (preg_match('~\b(?:app|checks)\b|!\(|\?|;|[a-z_]\w*\.clone~',self::mask($value)) || isset($values[$m[2]])) break;
                $values[$m[2]] = [$m[1],$value];
                $body = ltrim(substr($body,$end+1),"\n");
            }
            $groups[$label.$line.$attributes.implode(',',array_keys($values)).$start.$body][] = [$whole,$test[0][1],$label,$row,$line,$attributes,$name,$start,$values,$body];
        }
        $edits = [];
        foreach ($groups as $rows) {
            if (count($rows)<2 || $rows[0][5]!=='') continue;
            [,,$label,,$line,,$name,$start,$values,$body] = $rows[0];
            $shared = [];
            foreach ($values as $variable=>$value) {
                if (count(array_unique(array_map(static fn($row)=>$row[8][$variable][1],$rows)))===1) $shared[$variable] = $value;
            }
            $parameters = array_diff_key($values,$shared);
            $base = trim(preg_replace('~[^a-z0-9]+~','_',strtolower(iconv('UTF-8','ASCII//TRANSLIT//IGNORE',$label) ?: '')),'_');
            if (strlen($base)>70) $base = rtrim(substr($base,0,strrpos(substr($base,0,71),'_') ?: 70),'_');
            if ($base==='' || ctype_digit($base[0]) || !str_contains($base,'_')) $base = "test_$base";
            for ($function=$base,$n=2;preg_match('~\bfn '.$function.'\b~',$code) || isset($taken[$function]);++$n) $function = $base.'_'.$n;
            $taken[$function] = true;
            $lets = '';
            foreach ($shared as $variable=>[$mut,$value]) $lets .= "    let $mut$variable = $value;\n";
            $list = [];
            foreach ($parameters as $variable=>[$mut]) {
                // The setup steps have variables too.
                if (preg_match('~\b'.$variable.'\b~',self::mask($start))) {
                    $lets .= "    let $mut$variable = row_$variable;\n";
                    $list[] = "row_$variable: Value";
                } else $list[] = "$mut$variable: Value";
            }
            $text = "// $label $line\nfn $function(".implode(', ',$list).
                ") -> Result<()> {\n$start$lets$body";
            foreach ($rows as $i=>[$whole,$at,,$row,,,$case,,$values]) {
                $text .= "// with data set $row\npub fn $case() -> Result<()> {\n    $function(".
                    implode(', ',array_map(static fn($variable)=>$values[$variable][1],array_keys($parameters))).")\n}\n";
                $edits[$at] = [strlen($whole),$i ? '' : null];
            }
            $edits[$rows[0][1]][1] = $text;
        }
        krsort($edits);
        // The rows follow their test.
        foreach ($edits as $at=>[$length,$text]) $code = substr_replace($code,$text,$at,$length);
        return $code;
    }

    public static function plainValue(string $code): string
    {
        return preg_match('~\A(?:text|Int|Bool)\(("(?:\\\\.|[^"\\\\])*"|-?\d+|true|false)\)\z~s',$code,$m) ? $m[1] : $code;
    }

    private function call(string $kind, string $inner): ?string
    {
        $parts = self::split($inner);
        $op = $kind==='scalar' ? array_shift($parts) : null;
        if (count($parts)!==2 || !ctype_digit($parts[0])) throw new RuntimeException("Unexpected call: $inner");
        $mode = isset($this->bindings[0][(int)$parts[0]]) ? 0 : 1;
        $php = $this->bindings[$mode][(int)$parts[0]] ?? throw new RuntimeException("Unknown binding $parts[0]");
        $php = $this->snippet($php);
        $args = self::vec($parts[1]);
        if ($args===null) {
            // The arguments are already a Vec: the snippet reads them as $args.
            $macro = ($op===null ? 'php' : 'scalar').($mode ? '_strict' : '').'!';
            return $macro.'(app, '.($op===null ? '' : "$op, ").self::literal($php).'; '.$this->transform($parts[1]).')';
        }
        $whole = preg_match('~\$args\b(?!\[\d+\])~',$php)===1;
        $names = $list = [];
        foreach ($args as $i=>$arg) {
            $shorthand = preg_match('~\A([a-z_]\w*)(?:\.clone\(\))?\z~',$arg,$m) ? $m[1] : null;
            if ($shorthand!==null && isset($names[$shorthand]) && !$whole && $op===null) {
                $php = preg_replace('~\$args\['.$i.'\]~','$'.$shorthand,$php);
                continue;
            }
            if ($shorthand!==null && (isset($names[$shorthand]) || $shorthand==='this' || $shorthand==='args' ||
                preg_match('~\$'.$shorthand.'\b~',$php))) $shorthand = null;
            $name = $shorthand ?? 'arg'.($i+1);
            while ($shorthand===null && (isset($names[$name]) || preg_match('~\$'.$name.'\b~',$php))) $name .= '_';
            $names[$name] = true;
            if (!$whole) $php = preg_replace('~\$args\['.$i.'\]~','$'.$name,$php);
            $list[] = $shorthand ?? "$name = ".$this->value($arg);
        }
        $macro = ($op===null ? 'php' : 'scalar').($mode ? '_strict' : '').'!';
        return $macro.'(app, '.($op===null ? '' : "$op, ").self::literal($php).implode('',array_map(static fn($a)=>", $a",$list)).')';
    }

    public static function literal(string $text): string
    {
        if (!strpbrk($text,"\"\\")) return '"'.$text.'"';
        $hashes = '#';
        while (str_contains($text,'"'.$hashes)) $hashes .= '#';
        return "r$hashes\"$text\"$hashes";
    }

    // --- PHP --------------------------------------------------------------

    private static function adapterFunctions(): array
    {
        if (self::$adapterFunctions===null) {
            preg_match_all('~^function &?(\w+)\(~m',file_get_contents(__DIR__.'/unit/adapter.php'),$m);
            self::$adapterFunctions = array_fill_keys(array_map('strtolower',$m[1]),true);
        }
        return self::$adapterFunctions;
    }

    private static function tokens(string $php): array
    {
        return array_slice(PhpToken::tokenize('<?php '.$php),1);
    }

    // Names that a snippet resolves in the adapter's namespace cannot become an alias.
    private function reserve(): void
    {
        $this->taken = array_fill_keys(self::RESERVED,true);
        foreach ($this->bindings as $arms) foreach ($arms as $php) {
            $tokens = array_values(array_filter(self::tokens($php),static fn($t)=>!$t->isIgnorable()));
            foreach ($tokens as $i=>$t) {
                $previous = $tokens[$i-1]->text ?? '';
                if ($t->is(T_STRING) && !in_array($previous,['->','?->','::'],true) &&
                    ((($tokens[$i+1]->text ?? '')!=='(' && ($tokens[$i+1]->text ?? '')!==':') || strtolower($previous)==='new')) $this->taken[strtolower($t->text)] = true;
            }
        }
    }

    private function snippet(string $php): string
    {
        $tokens = self::tokens($this->rename($php));
        $text = '';
        $count = count($tokens);
        foreach ($tokens as $i=>$t) {
            if (!$t->is(T_NAME_FULLY_QUALIFIED)) {
                $text .= $t->text;
                continue;
            }
            $previous = $next = '';
            for ($j=$i-1;$j>=0;--$j) if (!$tokens[$j]->isIgnorable()) { $previous = strtolower($tokens[$j]->text); break; }
            for ($j=$i+1;$j<$count;++$j) if (!$tokens[$j]->isIgnorable()) { $next = $tokens[$j]->text; break; }
            $name = substr($t->text,1);
            if ($next==='(' && $previous!=='new') {
                $short = str_starts_with($name,'PestRustUnit\\') ? substr($name,13) : $name;
                $text .= !str_contains($short,'\\') && ($short!==$name || !isset(self::adapterFunctions()[strtolower($name)])) ? $short : $t->text;
            } elseif (in_array(strtolower($name),['null','true','false'],true)) $text .= $name;
            elseif ($next!=='::' && !str_contains($name,'\\') && defined($name)) $text .= $t->text;
            else $text .= $this->alias($name) ?? $t->text;
        }
        $text = self::unwrap($text);
        return preg_match('~\$this\b~',$text) ? '/* own $this */ '.$text : preg_replace('~(?<!->|::)\bcontext\(\)~','$this',$text);
    }

    private function alias(string $name): ?string
    {
        if (isset($this->uses[$name])) return $this->uses[$name];
        $alias = substr(strrchr('\\'.$name,'\\'),1);
        $key = strtolower($alias);
        if (isset($this->taken[$key])) return null;
        $this->taken[$key] = true;
        return $this->uses[$name] = $alias;
    }

    // ($a->b($c))->d() is $a->b($c)->d(): drop the parentheses around a plain chain.
    private static function unwrap(string $php): string
    {
        $tokens = self::tokens($php);
        $n = count($tokens);
        $drop = [];
        for ($i=0;$i<$n;++$i) {
            if ($tokens[$i]->text!=='(') continue;
            $previous = $i ? $tokens[$i-1] : null;
            // Only after an operator or an opening bracket: anything else is a call, as in Sleep::for($x).
            if ($previous && $previous->is(T_WHITESPACE)) $previous = $tokens[$i-2] ?? null;
            if ($previous && !in_array($previous->text,['(','[',',','=>','=','.','?',':','??','+','-','*','/','<','>','<=','>=','==','===','!=','!==','&&','||','!'],true)) continue;
            for ($depth=0,$j=$i;$j<$n;++$j) {
                if (RustTidy::turn($tokens[$j])>0) ++$depth;
                elseif (RustTidy::turn($tokens[$j])<0 && --$depth===0) break;
            }
            $next = $tokens[$j+1]->text ?? '';
            if ($j===$n || !in_array($next,['->',')',',',']',''],true)) continue;
            $plain = $j>$i+1 && ($tokens[$i+1]->is([T_VARIABLE,T_STRING,T_NAME_FULLY_QUALIFIED]) || $tokens[$i+1]->text==='(');
            for ($depth=0,$k=$i+1;$plain && $k<$j;++$k) {
                $t = $tokens[$k];
                if (RustTidy::turn($t)<0) { --$depth; continue; }
                if (RustTidy::turn($t)>0) { ++$depth; continue; }
                if (!$depth) $plain = $t->is([T_VARIABLE,T_STRING,T_NAME_FULLY_QUALIFIED,T_OBJECT_OPERATOR,T_DOUBLE_COLON,T_CLASS]);
            }
            if ($plain) $drop[$i] = $drop[$j] = true;
        }
        $text = '';
        foreach ($tokens as $i=>$t) if (!isset($drop[$i])) $text .= $t->text;
        return $text;
    }

    // --- File -------------------------------------------------------------

    // $cases: rust id => label. Returns [source, rust id => function name].
    public function render(array $cases, string $path): array
    {
        $this->reserve();
        $names = [];
        preg_match_all('~\bfn (\w+)\b~',$this->code,$functions);
        $used = array_fill_keys($functions[1],true);
        foreach ($cases as $id=>$label) {
            $name = trim(preg_replace('~[^a-z0-9]+~','_',strtolower(iconv('UTF-8','ASCII//TRANSLIT//IGNORE',
                preg_replace('~(?<=[a-z0-9])(?=[A-Z])~','_',$label)) ?: '')),'_');
            if (strlen($name)>80) $name = rtrim(substr($name,0,strrpos(substr($name,0,81),'_') ?: 80),'_');
            if ($name==='' || ctype_digit($name[0])) $name = "case_$name";
            if (!str_contains($name,'_')) $name = "test_$name"; // Never a keyword or a runtime item.
            $base = $name;
            for ($i=2;isset($used[$name]);++$i) $name = $base.'_'.$i;
            $used[$name] = true;
            $names[$id] = $name;
        }
        $code = $this->code;
        $code = preg_replace('~^#\[(?:cfg_attr\(test, test\)|test)\]\n~m','',$code);
        $code = preg_replace_callback('~^fn (case_\w+)\(\) -> Result<\(\)> \{~m',static fn($m)=>'pub fn '.$names[$m[1]].'() -> Result<()> {',$code);
        $code = preg_replace('~Application::(?:start_case\("case_\w+"\)|start\(\))~','Application::for_case()',$code);
        $code = preg_replace('~Application::start_isolated\("case_\w+"\)~','Application::for_isolated_case()',$code);
        $code = preg_replace('~\bfinish_checks\("case_\w+", &checks, setup_checks\)~','checks.finish(setup_checks)',$code);
        $code = preg_replace('~\breport_checks\("case_\w+", &checks\)~','checks.report()',$code);
        $code = preg_replace('~if std::env::var_os\("UNIT_REPORT_CHECKS"\)\.is_some\(\) \{ eprintln!\("case_\w+: (\d+) checks"\); \}~','Checks::new(std::cell::Cell::new($1)).report();',$code);
        $code = preg_replace('~\bsetup_f0_~','setup_',$code);
        $code = RustTidy::apply($this->transform($code),$this->alias(...));
        if (preg_match('~^.*(?<![\w-])case_f\d+_\d.*$~m',$code,$m)) throw new RuntimeException("A case id remains: ".substr(trim($m[0]),0,200));
        $steps = new RustSteps(function (string $name): string {
            $class = array_search($name,$this->uses,true);
            // A name without a namespace or an import is a class of the adapter, where the steps run.
            return $class!==false ? $class : (str_contains($name,'\\') ? ltrim($name,'\\') : 'PestRustUnit\\'.$name);
        },$this->isEnumCase ?? static fn()=>false);
        [$code,$declarations] = $steps->finish($steps->apply($code),$this->classItem(...),$this->enumItem(...));
        $code = $this->datasets(self::awaits(preg_replace('~\b(\w+)\.clone\(\)(?=\.assert_)~','$1',$code)));
        $code = RustClosures::apply($code);
        // A class that only the Rust steps name needs no import in PHP.
        preg_match_all(self::TOKENS,$code,$snippets);
        $php = implode("\n",array_filter($snippets[0],static fn($token)=>$token[0]==='"' || $token[0]==='r')).$this->items[0].$this->items[1];
        $this->uses = array_filter($this->uses,static fn($alias)=>preg_match('~\b'.$alias.'\b~',$php)===1);
        $head = "// $path\n";
        $head .= $declarations;
        if ($this->enums) {
            $short = array_diff($this->enums,array_keys(self::rustItems()));
            sort($short,SORT_STRING|SORT_FLAG_CASE);
            if ($short) $head .= 'use enums::{'.implode(', ',$short)."};\n";
        }
        if ($this->uses) {
            ksort($this->uses,SORT_STRING|SORT_FLAG_CASE);
            $head .= "php_use! {\n".implode('',array_map(static fn($name)=>'    '.str_replace('\\','::',$name).";\n",array_keys($this->uses)))."}\n";
        }
        $tail = '';
        foreach ($this->items as $mode=>$items) {
            if ($items==='') continue;
            $tail .= ($mode ? 'php_items_strict!' : 'php_items!').'('.self::literal("\n".$this->rename($items)."\n").");\n";
        }
        return [$head."\n".trim($code)."\n".($tail==='' ? '' : "\n".self::PHP_FUNCTIONS."\n$tail"),$names];
    }
}

// The compiler, with the helpers and sources that every test shares already read. Reading them
// takes most of the time of a translation of one file, and they seldom change: $index keeps the
// result, if reading took $slow milliseconds and the index takes less than half of that. Also returns
// what saves it, or null. Its key has the contents of every file read.
function sharedCompiler(array $helpers, ?string $index, int $slow): array
{
    if ($index===null) return [new UnitCompiler($helpers,suiteSource:true),null];
    $hash = hash_init('sha256');
    $add = static fn(string ...$parts)=>array_map(static fn($part)=>hash_update($hash,strlen($part).':'.$part),$parts);
    $translator = [...glob(__DIR__.'/*.php'),...glob(__DIR__.'/unit/*.php'),(new ReflectionClass(PhpParser\ParserFactory::class))->getFileName()];
    // Composer's list has the version of the parser.
    $installed = getcwd().'/vendor/composer/installed.json';
    if (is_file($installed)) $translator[] = $installed;
    $add(PHP_VERSION,getcwd(),json_encode($helpers,JSON_THROW_ON_ERROR));
    // Before reading any of them to build the index: a file that changes meanwhile changes the next key.
    foreach ($helpers as $helper) {
        $path = str_starts_with($helper,'--sources=') ? substr($helper,strlen('--sources=')) : $helper;
        if (str_starts_with($path,'--')) continue;
        if (!is_dir($path)) $translator[] = $path;
        // In the order of the folder, which the compiler keeps.
        else foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($path)) as $file)
            if ($file->isFile() && $file->getExtension()==='php') $translator[] = (string)$file;
    }
    foreach ($translator as $file) $add(str_replace(__DIR__,'',$file),is_link($file) ? 'link' : '',hash_file('xxh128',$file));
    $key = hash_final($hash);
    $saved = is_file($index) ? (string)file_get_contents($index) : '';
    // A key alone says that these sources are read sooner than their index.
    $worth = $saved!==$key;
    if ($worth && substr($saved,0,64)===$key) {
        $compiler = @unserialize(substr($saved,64));
        if ($compiler instanceof UnitCompiler) return [$compiler,null];
    }
    unset($saved);
    $start = hrtime(true);
    $compiler = new UnitCompiler($helpers,suiteSource:true);
    $took = (hrtime(true)-$start)/1_000_000;
    // A small application reads its sources as fast as the index.
    if (!$worth || $took<$slow) return [$compiler,null];
    return [$compiler,static function () use ($index,$key,$compiler,$slow,$took): void {
        $data = serialize($compiler);
        // PHP reads about 85 KB of it in a millisecond. With the trees of many classes that is more than their sources
        // take, and twice the memory in each process that translates.
        if ($slow && strlen($data)>$took*85_000/2) $data = '';
        // Two runs can save at once. The index only saves time: without it, the next run reads the sources.
        $new = $index.'.'.getmypid();
        if (@file_put_contents($new,$key.$data)===false || !@rename($new,$index)) @unlink($new);
    }];
}

// BootFiles loads these declarations before the runner builds Pest's contexts.
// Keep the original functions in PHP, just like global functions loaded by Composer.
function pestHelperFiles(string $root): iterable
{
    $dir = "$root/tests/Helpers";
    if (is_file("$dir.php") && !is_link("$dir.php")) yield "$dir.php";
    if (!is_dir($dir) || is_link($dir)) return;
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir,FilesystemIterator::SKIP_DOTS)) as $file)
        if ($file->isFile() && !$file->isLink() && $file->getExtension()==='php') yield $file->getPathname();
}

// php source.php CONFIG.json, from the application root. CONFIG: {target, helpers, options, jobs, only, files, skip, whole, datasets, index, index_millis}
if (realpath($argv[0])===__FILE__) {
    $config = json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
    $root = getcwd();
    $target = $config['target'];
    $helpers = [];
    foreach ($config['helpers'] as $pattern) {
        $found = glob($root.'/'.$pattern) ?: throw new RuntimeException("No helper matches $pattern");
        array_push($helpers,...$found);
    }
    // The functions that Composer loads with the application.
    $composer = json_decode((string)@file_get_contents("$root/composer.json"),true) ?: [];
    foreach (array_unique([...$composer['autoload']['files'] ?? [],...$composer['autoload-dev']['files'] ?? []]) as $file)
        if (str_ends_with($file,'.php') && is_file("$root/$file") && !in_array("$root/$file",$helpers,true) && !in_array($file,$config['sources'],true)) $config['sources'][] = $file;
    foreach ($config['sources'] as $source) {
        if (!file_exists("$root/$source")) throw new RuntimeException("Missing source $source");
        $helpers[] = "--sources=$root/$source";
    }
    foreach (pestHelperFiles($root) as $path)
        if (!in_array($path,$helpers,true) && !in_array("--sources=$path",$helpers,true)) $helpers[] = "--sources=$path";
    if ($config['preserve_inactive']) $helpers[] = '--preserve-inactive';
    // A partial translation: files, or folders with everything in them.
    $only = $config['only'] ?? [];
    $files = $config['files'];
    if (!$files) throw new RuntimeException('No test matches '.implode(', ',$only));
    sort($files,SORT_STRING);
    [$compiler,$save] = sharedCompiler($helpers,$config['index'] ?? null,$config['index_millis'] ?? 150);
    $compiler->testingApi = true;
    $compiler->applicationRoot = $root;
    // The files that the configuration leaves out.
    $out = array_values(array_intersect($files,$config['skip'] ?? []));
    $files = array_values(array_diff($files,$out));
    $asks = isset($config['datasets']);
    $whole = $config['whole'] ?? false;
    if ($whole && !$asks) throw new RuntimeException('Running untranslated tests requires Pest discovery');
    // What the syntax does not say, PHP can: the rows of a computed data set, or what the file declares. Pest starts now
    // with the files that look so, and the process that translates one waits for its answer.
    $early = $whole ? [...$files,...$out] : ($asks ? array_values(array_filter($files,static fn($path)=>
        preg_match('/->with\(\s*(?!\[|\)|[\'"])|^\s*\}?\)(?:->\w+\([^()]*\))*->with\(\s*[\'"]|\bdataset\(|DataProvider\(|@dataProvider/m',(string)file_get_contents("$root/$path")))) : []);
    $asking = $early ? askPest($config,$early,"$target/rows-early.json") : null;
    [$manifest,$enums] = translateAll($compiler,$files,$config,$early,$root,$target);
    foreach ($out as $path) $manifest[$path] = ['sha256'=>hash_file('sha256',"$root/$path"),'cases'=>[],'inactive'=>[],'skip'=>true,'review'=>[['reason'=>'left out by skip in [translate]']]];
    if ($save) $save();
    if ($asking) proc_close($asking);
    $tests = $early ? pestTests("$target/rows-early.json") : [];
    $left = array_keys(array_filter($manifest,static fn($row)=>isset($row['review'])));
    if ($asks) {
        // In whole mode the early discovery already includes every file.
        $rest = array_values(array_diff(array_filter($left,static fn($path)=>pestHelps($manifest[$path],"$root/$path",$config) && !isset($manifest[$path]['asked'])),$early));
        if ($rest) {
            proc_close(askPest($config,$rest,"$target/rows.json"));
            $tests += $more = pestTests("$target/rows.json");
            $rest = array_values(array_filter($rest,static fn($path)=>isset($more[$path]) && !isset($manifest[$path]['skip']) && pestHelps($manifest[$path],"$root/$path",$config)));
            [$again,$names] = translateAll($compiler,$rest,$config,[],$root,$target,$more,$manifest);
            $manifest = $again+$manifest;
            $enums += $names;
        }
        if ($whole) foreach (array_keys($manifest) as $path) {
            // The translator may have accepted one test and missed another in the same file.
            // Compare every file against discovery, even when there were no review items.
            // Files of plain text (no PHP opening tag) declare no tests, even when named *Test.php.
            if (($tests[$path] ?? null)===[] && !str_contains((string)file_get_contents("$root/$path"),'<?')) {
                fwrite(STDERR,"$path: no PHP code, no tests registered\n");
                continue;
            }
            if (($tests[$path] ?? null)===[] && !empty($manifest[$path]['inactive']) && !$manifest[$path]['cases'] && !isset($manifest[$path]['review'])) continue;
            if (($tests[$path] ?? null)===[] && !$manifest[$path]['cases'] && abstractTestFile("$root/$path")) {
                unset($manifest[$path]['review']);
                continue;
            }
            if (empty($tests[$path])) throw new RuntimeException("Pest could not discover tests in $path");
            runWhole($manifest[$path],$tests[$path],$path,"$target/".rustFile($path));
        }
    }
    foreach ($manifest as &$row) unset($row['asked']);
    unset($row);
    foreach (glob("$target/rows*.json*") as $file) unlink($file);
    if (is_dir("$target/own")) {
        foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$target/own",FilesystemIterator::SKIP_DOTS),RecursiveIteratorIterator::CHILD_FIRST) as $file)
            $file->isDir() ? rmdir((string)$file) : unlink((string)$file);
        rmdir("$target/own");
    }
    // `suite` translates again when the configuration says something else.
    if ($whole) foreach (array_keys($manifest) as $path) $manifest[$path]['untranslated'] = 'php';
    ksort($manifest,SORT_STRING);
    ksort($enums,SORT_STRING);
    if ($enums) file_put_contents("$target/enums.rs","// Generated by `cargo laravel-test suite translate`: the application's enums that the tests use.\n\n".
        implode("\n",array_map($compiler->rustEnum(...),array_keys($enums))));
    // One line per test file keeps two branches that change different tests free of conflicts.
    $lines = [];
    foreach ($manifest as $path=>$row) $lines[] = json_encode($path,JSON_UNESCAPED_SLASHES).': '.json_encode($row,JSON_THROW_ON_ERROR|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE);
    file_put_contents("$target/manifest.json","{\n".implode(",\n",$lines)."\n}\n");
    $sum = static fn($key)=>array_sum(array_map(static fn($row)=>is_array($row[$key] ?? 0) ? count($row[$key]) : $row[$key],$manifest));
    $incomplete = array_filter($manifest,static fn($row)=>isset($row['review']));
    echo count($manifest)," files, ",$sum('cases')," active cases, ",count($incomplete)," incomplete files\n";
    foreach (array_keys($incomplete) as $path) echo "incomplete: $path\n";
}

// The first absolute path of the project that a translation has and its test, $written, does not. The root can also begin a
// longer name, or an address such as /application: it counts alone, or before something that the project has.
function diskPath(string $code, string $root, string $written): ?string
{
    preg_match_all('~(?<![\w.-])'.preg_quote($root,'~').'(?:/([^/\s"\'\\\\]+)[^\s"\'\\\\]*)?(?![\w-])~',$code,$found,PREG_SET_ORDER);
    foreach ($found as $match) {
        if ((!isset($match[1]) || file_exists("$root/$match[1]")) && !str_contains($written,$match[0])) return $match[0];
    }
    return null;
}

// tests/Feature/UserTest.php is Feature/UserTest.rs. One that is not below tests/ keeps its whole path.
function rustFile(string $path): string
{
    if (in_array('..',explode('/',$path),true)) throw new RuntimeException("Unexpected test path: $path");
    return preg_replace('~^tests/|\.php$~','',$path).'.rs';
}

// Only a successful empty discovery can confirm that this is a contract, not a missing test.
function abstractTestFile(string $file): bool
{
    global $parser;
    $classes = (new PhpParser\NodeFinder)->findInstanceOf($parser->parse(file_get_contents($file)) ?? [],PhpParser\Node\Stmt\Class_::class);
    return count($classes)===1 && $classes[0]->isAbstract() && (string)$classes[0]->name===basename($file,'.php');
}

// The tests of a file that have no translation, as cases that PHP runs whole.
function runWhole(array &$row, array $tests, string $path, string $file): void
{
    $have = array_fill_keys([...array_column($row['cases'],1),...$row['inactive']],true);
    $names = array_fill_keys(array_column($row['cases'],0),true);
    $code = '';
    foreach ($tests as $entry) {
        [$test,$rows,$browser] = $entry;
        // One that a browser runs needs the server of Pest's plugin, and false is a data set that PHP could not compute.
        if (in_array($test,$row['inactive'],true)) continue;
        if ($browser) {
            $row['browser'][] = $test;
            fwrite(STDERR,"$path: $test requires the Pest browser runner\n");
            continue;
        }
        $unavailable = $rows===false || $rows===[];
        if ($unavailable) {
            $reason = $entry[3] ?? 'unavailable data set or dependency';
            $row['review'][] = ['name'=>$test,'reason'=>$reason];
            $rows = null;
        }
        if ($rows!==null && !is_array($rows)) throw new RuntimeException("$path: cannot run $test (unavailable data set)");
        if (isset($seen[$test])) throw new RuntimeException("$path: duplicate test $test");
        $seen[$test] = true;
        foreach ($rows ?? [['',0]] as $item) {
            if (!is_array($item) || !is_string($item[0] ?? null) || ($rows!==null && $item[0]==='') || !is_int($item[1] ?? null) || $item[1]<0)
                throw new RuntimeException("$path: invalid row for $test");
            [$label] = $item;
            $phpunit = $label!=='' && ($label[0]==='#' || $label[0]==='"');
            $name = $label==='' ? $test : "$test with data set ".($phpunit ? $label : "\"$label\"");
            if (isset($labels[$name])) throw new RuntimeException("$path: duplicate case $name");
            $labels[$name] = true;
            if (isset($have[$name]) && !$unavailable) continue;
            if ($unavailable && isset($have[$name])) $name .= ' (untranslated)';
            $base = 'php_'.trim(substr(preg_replace('~[^a-z0-9]+~','_',strtolower(iconv('UTF-8','ASCII//TRANSLIT//IGNORE',$name) ?: '')),0,76),'_');
            for ($function=$base,$i=2;isset($names[$function]);++$i) $function = $base.'_'.$i;
            $names[$function] = true;
            $row['cases'][] = [$function,$name,'php'];
            if ($unavailable) {
                $code .= "\npub fn $function() -> Result<()> {\n    Err(".quoteRs("Untranslated: $reason").".into())\n}\n";
                continue;
            }
            $bytes = $item[2] ?? null;
            $expression = $bytes===null ? '$row' : 'hex2bin($row)';
            $code .= "\n// ".strtr($name,["\n"=>' ',"\r"=>' '])."\n".'// The translator has no form for it: PHP runs it whole.'."\npub fn $function() -> Result<()> {\n    let mut app = Application::for_case()?;\n".
                '    let result = php!(app, "WholeTest::run($test, '.$expression.', '.count($rows ?? []).')", test = '.quoteRs($test).', row = '.quoteRs($bytes ?? $label).")?;\n    whole_case(app, result)\n}\n";
        }
    }
    if ($code==='') return;
    if (!is_dir(dirname($file))) mkdir(dirname($file),0777,true);
    $written = is_file($file) ? (string)file_get_contents($file) : "// $path\n";
    // The functions of PHP are the end of the file.
    $at = strpos($written,"\n".RustSource::PHP_FUNCTIONS) ?: strlen($written);
    file_put_contents($file,rtrim(substr($written,0,$at))."\n".$code.substr($written,$at));
}

// Asks Pest for the tests of these files, and for the rows of their data sets (runner/datasets.php).
function askPest(array $config, array $files, string $rows)
{
    file_put_contents("$rows.files",json_encode($files,JSON_THROW_ON_ERROR));
    $null = ['file','/dev/null','r+'];
    return proc_open('APP_ENV=testing UNIT_JOBS='.(int)$config['jobs'].' '.escapeshellarg(PHP_BINARY).' -d memory_limit=2G '.escapeshellarg($config['datasets']).' '.
        escapeshellarg($rows).' '.escapeshellarg("$rows.files").'; : > '.escapeshellarg("$rows.done"),[$null,$null,$null],$pipes);
}

// What it answered, once it ends: the tests of each file that Pest could load.
function pestTests(string $rows): array
{
    for ($i=0;$i<60_000 && !is_file("$rows.done");++$i) {
        usleep(2000);
        clearstatcache(true,"$rows.done");
    }
    return array_filter(is_file($rows) ? (json_decode((string)file_get_contents($rows),true) ?: []) : [],is_array(...));
}

// Whether PHP helps with a file: with its data sets and with what it declares. For another reason, a second translation
// gives the same.
function pestHelps(array $row, string $path, array $config): bool
{
    return isset($row['review']) && (declaresClass($path,$config) || array_any($row['review'],static fn($item)=>
        preg_match('/data ?set|data provider|literal collection|test class|namespace|named double|file setup|only application classes|unresolved class/',$item['reason'])));
}

// PHP loads the file for the tests without a translation, with its classes: the others need the same ones.
function declaresClass(string $path, array $config): bool
{
    return ($config['whole'] ?? false) && preg_match('/^\s*(?:(?:final|abstract|readonly)\s+)*(?:class|interface|trait|enum)\s+\w/m',(string)file_get_contents($path));
}

// Translates a file with what Pest answered, where it has more tests than before.
function translateAgain(UnitCompiler $compiler, string $path, array $tests, array $row, array $config, string $root, string $target, array &$enums): array
{
    $compiler->ownFile = true;
    $compiler->knownRows = array_column(array_filter($tests,static fn($test)=>is_array($test[1])),1,0);
    $names = [];
    $file = rustFile($path);
    if (!is_dir("$target/own")) @mkdir("$target/own");
    $again = translate($compiler,$path,$root,"$target/own",$names);
    $compiler->ownFile = false;
    $compiler->knownRows = [];
    // The first translation needs less of PHP.
    if (count($again['cases'])<=count($row['cases']) && !declaresClass("$root/$path",$config)) return $row;
    if (!is_dir(dirname("$target/$file"))) @mkdir(dirname("$target/$file"),0777,true);
    if (is_file("$target/own/$file")) rename("$target/own/$file","$target/$file");
    elseif (is_file("$target/$file")) unlink("$target/$file");
    $enums += $names;
    return $again;
}

// Translates the files, several at the same time. Returns their rows of the manifest and the enums they use.
// $early: the files that Pest already answers for. Or $known: what it answered, and $manifest, the rows of the first time.
function translateAll(UnitCompiler $compiler, array $files, array $config, array $early, string $root, string $target, array $known=[], array $manifest=[]): array
{
    if (!$files) return [[],[]];
    $jobs = max(1,min((int)$config['jobs'],count($files)));
    $early = array_fill_keys($early,true);
    $known = $early ? null : $known;
    // Largest first, so that the last process is busy for less time.
    // Stat each file once. The stable sort keeps the input order for equal sizes.
    $sizes = array_map('filesize',$files);
    arsort($sizes,SORT_NUMERIC);
    $order = array_map(static fn($i)=>$files[$i],array_keys($sizes));
    // The processes share the position of this file: each one takes the next number when it ends with a test file.
    $queue = tmpfile();
    fwrite($queue,pack('N*',...array_keys($order)));
    rewind($queue);
    stream_set_read_buffer($queue,0);
    $children = [];
    for ($job=0;$job<$jobs;++$job) {
        $rows = tempnam(sys_get_temp_dir(),'translate');
        $pid = pcntl_fork();
        if ($pid<0) throw new RuntimeException('Cannot fork');
        if ($pid) { $children[$pid] = $rows; continue; }
        try {
            $out = fopen($rows,'w');
            $enums = [];
            // Looking for cycles goes through the whole index of the project each time, which is in use until the end, and
            // finds little: it is done when a process has grown, and not whenever many objects could be in one.
            gc_disable();
            $kept = memory_get_usage();
            $save = static fn(string $path, array $row)=>fwrite($out,json_encode([$path,$row],JSON_THROW_ON_ERROR|JSON_UNESCAPED_SLASHES|JSON_UNESCAPED_UNICODE)."\n");
            // The first file that turns out to need Pest: this process asks for it, and goes on with others meanwhile, so a
            // project with one waits for nothing. One question answers for the rest at the end: each boots the application.
            $later = [];
            $answered = static function (bool $wait) use (&$later,&$enums,$compiler,$config,$root,$target,$save): void {
                foreach ($later as $path=>[$asking,$answer,$row]) {
                    if (!$wait && !is_file("$answer.done")) continue;
                    if ($tests = pestTests($answer)[$path] ?? null) $row = translateAgain($compiler,$path,$tests,$row,$config,$root,$target,$enums);
                    $save($path,['asked'=>true]+$row);
                    proc_close($asking);
                    unset($later[$path]);
                }
            };
            while (strlen($next=(string)fread($queue,4))===4) {
                $path = $order[unpack('N',$next)[1]];
                $row = $manifest[$path] ?? translate($compiler,$path,$root,$target,$enums);
                if (isset($early[$path]) && pestHelps($row,"$root/$path",$config)) $known ??= pestTests("$target/rows-early.json");
                if (isset($known[$path]) && pestHelps($row,"$root/$path",$config)) $row = translateAgain($compiler,$path,$known[$path],$row,$config,$root,$target,$enums);
                elseif (!$manifest && !isset($early[$path]) && isset($config['datasets']) && !($config['whole'] ?? false) &&
                    pestHelps($row,"$root/$path",$config) && @fopen("$target/rows-asked.json",'x')) {
                    $answer = "$target/rows-".getmypid().'-'.unpack('N',$next)[1].'.json';
                    $later[$path] = [askPest($config,[$path],$answer),$answer,$row];
                    continue;
                }
                $save($path,$row);
                $answered(false);
                if (memory_get_usage()-$kept>256<<20) {
                    gc_collect_cycles();
                    $kept = memory_get_usage();
                }
            }
            $answered(true);
            fwrite($out,json_encode([null,array_keys($enums)],JSON_THROW_ON_ERROR)."\n");
            exit(0);
        } catch (Throwable $error) {
            fwrite(STDERR,($path ?? '').': '.$error->getMessage().' at '.basename($error->getFile()).':'.$error->getLine()."\n");
            exit(1);
        }
    }
    $manifest = $enums = [];
    $failed = false;
    foreach ($children as $pid=>$rows) {
        pcntl_waitpid($pid,$status);
        if (!pcntl_wifexited($status) || pcntl_wexitstatus($status)!==0) $failed = true;
        foreach (file($rows) as $line) {
            [$path,$row] = json_decode($line,true,flags:JSON_THROW_ON_ERROR);
            if ($path===null) $enums += array_fill_keys($row,true);
            elseif (isset($manifest[$path])) throw new RuntimeException("Translated twice: $path");
            else $manifest[$path] = $row;
        }
        unlink($rows);
    }
    if ($failed) exit(1);
    if ($missing=array_diff($files,array_keys($manifest))) throw new RuntimeException('Missing translations: '.implode(', ',$missing));
    return [$manifest,$enums];
}

function translate(UnitCompiler $compiler, string $path, string $root, string $target, array &$enums): array
{
    $sum = hash_file('sha256',"$root/$path");
    [$report,$code,$bindings,$strict] = $compiler->compileBatch(["$root/$path"],true);
    if ($sum!==$report['files'][0]['sha256'] || $sum!==hash_file('sha256',"$root/$path")) throw new RuntimeException("Changed while translating $path");
    $row = ['sha256'=>$sum,'cases'=>[],'inactive'=>[]];
    if ($report['loads'] ?? []) $row['loads'] = $report['loads'];
    // A file that can write in the application's folders, and "alone", its cases that change files there or in a disk that is
    // not a fake: they run one after another, as in Pest, as the application can write the same file.
    $text = (string)file_get_contents("$root/$path");
    if (!empty($report['writing']) || ((preg_match('/_path\(|\bconfig\(|\bApp::\w*[pP]ath\(/',$text) || !preg_match('/\b(?:sys_get_temp_dir|tempnam|tmpfile)\(/',$text)) &&
        preg_match('/(?<![>:$\w])(?:file_put_contents|unlink|touch|mkdir|rmdir|rename|copy|fopen|symlink)\(|\bFile::(?:put|append|prepend|delete|make|ensure|copy|move|clean|replace)\w*\(/',$text)) ||
        (preg_match('/\bStorage::(?:disk\([^()]*\)->)?(?:put|append|prepend|delete|make|copy|move)\w*\(/',$text) && !preg_match('/\bStorage::(?:fake|persistentFake)\(/',$text))) {
        $row['writes'] = true;
        $alone = array_fill_keys($report['writing'] ?? [],true);
    }
    // `suite test` translates the file again when one of them changes.
    if ($sources = $compiler->usedSources($root,(bool)($report['incomplete'] ?? []))) $row['sources'] = $sources;
    // Dataset names can contain truncated absolute paths.
    $clean = static fn($name)=>str_replace([$root.'/',getenv('HOME').'/'],['','~/'],$name);
    if ($report['incomplete'] ?? []) $row['review'] = json_decode(str_replace($root.'/','',json_encode($report['incomplete'][0]['review'],JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR)),true);
    foreach ($report['inactive'] ?? [] as $case) $row['inactive'][] = $clean($case['name']);
    if (!$report['cases']) return $row;
    $code = preg_replace_callback('~text\("'.preg_quote($root,'~').'/([^"]+)"\)~',
        static fn($m)=>'text(&std::env::current_dir()?.join("'.$m[1].'").to_string_lossy())',$code);
    // The comment above each case has the name too, with the whole path when it is short.
    $code = preg_replace_callback('~^// .*$~m',static fn($m)=>$clean($m[0]),$code);
    if (diskPath("$code\n$bindings\n$strict",$root,$text)!==null) {
        $row['review'] = [['reason'=>'an absolute path in the translation']];
        return $row;
    }
    $labels = [];
    foreach ($report['cases'] as $case) $labels[$case['rust']] = $clean($case['name']);
    $rust = new RustSource($code,$bindings,$strict,$compiler->enumName(...),$compiler->isEnumCase(...));
    [$source,$names] = $rust->render($labels,$path);
    // The steps in Rust can name enums that the compiler left to PHP.
    if ($sources = $compiler->usedSources($root,(bool)($report['incomplete'] ?? []))) $row['sources'] = $sources;
    $enums += $rust->enums;
    foreach ($labels as $id=>$label) {
        $row['cases'][] = in_array($id,$report['isolated'] ?? [],true) ? [$names[$id],$label,'isolated'] : [$names[$id],$label];
        if (isset($alone[$id])) $row['alone'][] = $names[$id];
    }
    $file = $target.'/'.rustFile($path);
    if (!is_dir(dirname($file))) @mkdir(dirname($file),0777,true);
    if (file_put_contents($file,$source)===false) throw new RuntimeException("Cannot write $file");
    return $row;
}
