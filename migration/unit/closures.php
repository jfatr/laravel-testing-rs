<?php
declare(strict_types=1);

// Writes the closures of a test as rust_fn!(...), which has the signature that PHP sees and the names
// of the test, and joins what the compiler splits around them: a value that only the next line reads,
// a condition in a block, or a shared variable's borrow. Nothing changes its place in PHP's order.
final class RustClosures
{
    private const string EFFECT = '~\?|\.now\(|!\s*[(\[]|\.result\(|\.truthy\(|\btext_contains\(~';
    // What can stand before a value without running anything.
    private const string BEFORE = '~\A(?:let (?:mut )?\w+ = |return |if |Ok\(|Bool\(|!|\(|\{\s*|&(?=\z)|\w+\.set\(|text_contains\()*\z~';

    public static function apply(string $code): string
    {
        $mask = RustSource::mask($code);
        // Each function by itself.
        $out = '';
        for ($at=0;preg_match('~^(?:pub )?(?:async )?fn \w+[^\n]*\{~m',$mask,$m,PREG_OFFSET_CAPTURE,$at);$at=$end) {
            $end = RustSource::close($mask,$m[0][1]+strlen($m[0][0])-1)+1;
            $out .= substr($code,$at,$m[0][1]-$at).self::item(substr($code,$m[0][1],$end-$m[0][1]));
        }
        $code = $out.substr($code,$at);
        // Their declarations are of the functions that the text still calls.
        if (!preg_match('~\bshared_value\((?!\w+\) = )~',$code)) $code = preg_replace('~^ *shared_value\(\w+\) = "sharedValue";\n~m','',$code);
        // rustfmt reads the body as a block, so the signature waits in its first line.
        $mask = RustSource::mask($code);
        if (preg_match_all('~\brust_fn!\(~',$mask,$all,PREG_OFFSET_CAPTURE)) foreach (array_reverse($all[0]) as [$text,$at]) {
            $open = $at+strlen($text);
            for ($i=$open;$mask[$i]!=='{';$i=($mask[$i]==='(' || $mask[$i]==='[' ? RustSource::close($mask,$i) : $i)+1);
            $code = substr($code,0,$open).'{ //~ '.preg_replace('~\s+~',' ',rtrim(substr($code,$open,$i-$open)))."\n".ltrim(substr($code,$i+1));
        }
        return $code;
    }

    private static function item(string $code): string
    {
        if (!preg_match('~app\.register\(|\.borrow\(\)|\.replace\(|\.truthy\(\)~',$code)) return $code;
        $code = self::closures(self::joined($code));
        return self::joined($code);
    }

    private static function joined(string $code): string
    {
        // What PHP runs has a grammar of its own: only the names in it count here.
        $mask = RustSource::mask($code);
        $php = [];
        $out = '';
        for ($at=0;preg_match('~\bphp_(?:class|fn)!\(~',$mask,$m,PREG_OFFSET_CAPTURE,$at);$at=$end) {
            $start = $m[0][1];
            $end = RustSource::close($mask,$start+strlen($m[0][0])-1)+1;
            $php[] = substr($code,$start,$end-$start);
            preg_match_all('~(?<!\w)(?<!(?<!\.)\.)[a-z_]\w*~',substr($mask,$start,$end-$start),$names);
            $out .= substr($code,$at,$start-$at).'php_part_'.(count($php)-1).'!('.implode(' ',array_unique($names[0])).')';
        }
        $code = self::simple($out.substr($code,$at));
        return $php ? preg_replace_callback('~\bphp_part_(\d+)!\([^()]*\)~',static fn($m)=>$php[(int)$m[1]],$code) : $code;
    }

    private static function simple(string $code): string
    {
        $code = preg_replace('~\b(\w+)\.borrow\(\)\.clone\(\)~','$1.get()',$code);
        do {
            $before = $code;
            $code = self::sets($code);
            $code = self::values($code);
            $code = self::conditions($code);
        } while ($code!==$before);
        $code = str_replace('.now().truthy()','.truthy()',$code);
        foreach (array_reverse(preg_match_all('~\btext_contains\(~',$mask=RustSource::mask($code),$all,PREG_OFFSET_CAPTURE) ? $all[0] : []) as [$text,$at]) {
            $open = $at+strlen($text)-1;
            $close = RustSource::close($mask=RustSource::mask($code),$open);
            $parts = RustSource::split(substr($code,$open+1,$close-$open-1));
            $parts = array_map(static fn($part)=>preg_replace('~\Atext\(("(?:\\\\.|[^"\\\\])*")\)\z~','$1',$part),$parts);
            $code = substr($code,0,$open+1).implode(', ',$parts).substr($code,$close);
        }
        return str_replace('app.this().now().set_attr(','app.set_attr(',$code);
    }

    // `count.replace(value);` is a statement of the compiler, and not a method of PHP.
    private static function sets(string $code): string
    {
        $mask = RustSource::mask($code);
        if (preg_match_all('~(?<=[;{}\s])(\w+)\.replace\(~',$mask,$all,PREG_OFFSET_CAPTURE)) foreach (array_reverse($all[0]) as [$text,$at]) {
            $end = RustSource::close($mask,$at+strlen($text)-1);
            if (($mask[$end+1] ?? '')===';' && preg_match('~[;{}]\s*\z~',self::code($mask,$code,$at)) ) $code = substr_replace($code,'.set(',$at+strpos($text,'.'),strlen('.replace('));
        }
        // let count = Shared::new(Null); count.set(0); the comment between them stays above.
        $code = preg_replace('~^( *let (\w+) = Shared::new\(Null\);\n)((?: *//[^\n]*\n)+)(?= *\2\.set\()~m','$3$1',$code);
        $mask = RustSource::mask($code);
        if (preg_match_all('~\blet (\w+) = Shared::new\(Null\);\s*\1\.set\(~',$mask,$all,PREG_OFFSET_CAPTURE)) foreach (array_reverse(array_keys($all[0])) as $i) {
            [$text,$at] = $all[0][$i];
            $name = $all[1][$i][0];
            $open = $at+strlen($text)-1;
            $end = RustSource::close($mask,$open);
            if (preg_match("~\\b$name\\b~",substr($mask,$open,$end-$open))) continue;
            $code = substr($code,0,$at)."let $name = Shared::new(".substr($code,$open+1,$end-$open).substr($code,$end+1);
        }
        return preg_replace_callback('~(Shared::new|\.set)\((?:Int\((-?\d+)\)|Bool\((true|false)\)|text\(("(?:\\\\.|[^"\\\\])*")\))\)~',
            static fn($m)=>"$m[1](".($m[2] ?? '').($m[3] ?? '').($m[4] ?? '').')',$code);
    }

    // The code before a place, without the comment above it.
    private static function code(string $mask, string $code, int $at): string
    {
        $from = max(0,$at-400);
        return preg_replace('~//[^\n]*\n\s*\z~','',substr($code,$from,$at-$from));
    }

    // Whether it is one operand: a name, a call or a chain of them.
    private static function operand(string $mask): bool
    {
        $flat = $mask;
        do { $flat = preg_replace('~\([^()\[\]{}]*\)|\[[^()\[\]{}]*\]|\{[^()\[\]{}]*\}~','',$last=$flat); } while ($flat!==$last);
        return preg_match('~\A\s*[A-Za-z_]\w*!?(?:(?:::|\s*\.\s*)\w+|\?|(?<=\w)!)*\s*\z~',$flat)===1 && !preg_match('~\A\s*(?:match|if|loop|unsafe|move)\b~',$mask);
    }

    // let sql = query.attr("sql").now(); if sql.truthy() { ... }
    private static function values(string $code): string
    {
        $mask = RustSource::mask($code);
        if (!preg_match_all('~\blet (\w+) = ~',$mask,$all,PREG_OFFSET_CAPTURE)) return $code;
        foreach (array_reverse(array_keys($all[0])) as $i) {
            [$text,$at] = $all[0][$i];
            $name = $all[1][$i][0];
            $from = $at+strlen($text);
            if (($end=self::end($mask,$from))===null || $mask[$end]!==';') continue;
            preg_match('~\G\s*~',$mask,$m,0,$end+1);
            $next = $end+1+strlen($m[0]);
            if (!preg_match('~\b'.$name.'\b~',$mask,$m,PREG_OFFSET_CAPTURE,$next)) continue;
            $use = $m[0][1];
            $lead = substr($mask,$next,$use-$next);
            if (strlen($lead)>200 || !preg_match(self::BEFORE,$lead)) continue;
            $after = $use+strlen($name);
            // The only one, in what is left of its block.
            if (self::reads($mask,$name,$next,$after)) continue;
            $value = substr($code,$from,$end-$from);
            $masked = substr($mask,$from,$end-$from);
            if (str_ends_with($lead,'&') || str_starts_with($value,'args.value(')) continue;
            $rest = substr($mask,$after,12);
            $copy = str_starts_with($rest,'.clone()');
            $now = str_ends_with($value,'.now()');
            $operand = self::operand($masked);
            $lazy = false;
            if (str_starts_with($rest,'.truthy()') || str_starts_with($rest,').truthy()')) {
                if (!$operand) continue;
                $lazy = true;
            } elseif (str_ends_with($lead,'text_contains(')) {
                $close = RustSource::close($mask,$next+strrpos($lead,'text_contains(')+13);
                $lazy = !preg_match(self::EFFECT,substr($mask,$after,$close-$after));
            } elseif (preg_match('~\.set\(\z~',$lead)) {
                if ($rest[0]!==')' && !$copy && !($rest[0]==='.' && $operand)) continue;
                $lazy = $rest[0]===')';
            } elseif (preg_match('~(?:Ok\(|\{\s*|(?:let (?:mut )?\w+ = |return |\A))\z~',$lead)) {
                // let value = value_2; or a chain that goes on.
                if (!$copy && !in_array($rest[0],[')',';'],true) && !($rest[0]==='.' && $operand) && !preg_match('~\A\s*\}~',$rest)) continue;
            } else continue;
            if ($lazy && $now) $value = substr($value,0,-6);
            $code = substr($code,0,$at).substr($code,$next,$use-$next).$value.substr($code,$after+($copy ? 8 : 0));
            $mask = substr($mask,0,$at).substr($mask,$next,$use-$next).substr($masked,0,strlen($value)).substr($mask,$after+($copy ? 8 : 0));
        }
        return $code;
    }

    // The end of the statement or of the block that starts here.
    private static function end(string $mask, int $from): ?int
    {
        for ($depth=0,$n=strlen($mask),$i=$from;$i<$n;++$i) {
            $i += strcspn($mask,'([{)]};',$i);
            if ($i>=$n) return null;
            $c = $mask[$i];
            if ($c===';') { if (!$depth) return $i; }
            elseif ($c==='(' || $c==='[' || $c==='{') ++$depth;
            elseif (!$depth--) return $i;
        }
        return null;
    }

    // Whether the block of a statement still reads a name after a place, before it declares it again.
    private static function reads(string $mask, string $name, int $from, int $at): bool
    {
        for ($end=$from,$n=strlen($mask);($stop=self::end($mask,$end))!==null && $mask[$stop]===';';$end=$stop+1);
        $end = $stop ?? $n;
        $rest = substr($mask,$at,$end-$at);
        if (!preg_match('~(let (?:mut )?)?(?<!\w)(?<!(?<!\.)\.)'.$name.'\b(?!\s*:[^:])~',$rest,$m)) return false;
        if (empty($m[1])) return true;
        // Declared again: its own value can read the old one, and in a block below it is another.
        $place = strpos($rest,$m[0]);
        $statement = self::end($rest,$place) ?? strlen($rest);
        if (preg_match('~(?<!\w)(?<!(?<!\.)\.)'.$name.'\b~',substr($rest,$place+strlen($m[0]),$statement-$place-strlen($m[0])))) return true;
        $before = substr($rest,0,$place);
        return substr_count($before,'{')>substr_count($before,'}') && self::reads($mask,$name,$from,$at+$statement);
    }

    private static function conditions(string $code): string
    {
        // ({ user.exists() }).truthy(), (found).truthy() and Bool(!found.truthy()).truthy()
        for ($at=0,$mask=RustSource::mask($code);preg_match('~\)\.truthy\(\)~',$mask,$m,PREG_OFFSET_CAPTURE,$at);) {
            $close = $m[0][1];
            $at = $close+1;
            $open = self::opens($mask,$close);
            if ($open===null) continue;
            $inner = trim(substr($code,$open+1,$close-$open-1));
            $bool = substr($mask,max(0,$open-4),min(4,$open))==='Bool' && !preg_match('~\w~',$mask[$open-5] ?? ' ');
            if (!$bool && preg_match('~[\w!\])>]~',$mask[$open-1] ?? ' ') && !preg_match('~(?<!\w)!\z~',substr($mask,max(0,$open-2),2))) continue;
            $from = $bool ? $open-4 : $open;
            $masked = RustSource::mask($inner);
            if ($masked==='') continue;
            if ($masked[0]==='{' && RustSource::close($masked,0)===strlen($masked)-1 && self::end($masked,1)===strlen($masked)-1) {
                $inner = trim(substr($inner,1,-1));
                $masked = RustSource::mask($inner);
                if (!$bool && !self::operand($masked)) continue;
            }
            if ($bool) $new = self::operand($masked) || preg_match('~\A!~',$masked) && self::operand(substr($masked,1)) ? $inner : "($inner)";
            elseif (self::operand($masked)) $new = "$inner.truthy()";
            else continue;
            $code = substr($code,0,$from).$new.substr($code,$close+10);
            $mask = RustSource::mask($code);
            $at = $from;
        }
        // if (a && b) {
        for ($at=0;preg_match('~\bif \(~',$mask,$m,PREG_OFFSET_CAPTURE,$at);) {
            $open = $m[0][1]+3;
            $at = $open+1;
            $close = RustSource::close($mask,$open);
            if (!preg_match('~\G\s*\{~',$mask,$_,0,$close+1)) continue;
            $code = substr($code,0,$open).substr($code,$open+1,$close-$open-1).substr($code,$close+1);
            $mask = RustSource::mask($code);
        }
        // A message that no check has.
        return preg_replace_callback('~\n\s*let Text\(message\) = text\("(?:\\\\.|[^"\\\\])*"\) else \{\s*return Err\("expected assertion message"\.into\(\)\);\s*\};(?=\s*([^\n]*;))~',
            static fn($m)=>preg_match('~\bmessage\b~',$m[1]) ? $m[0] : '',$code);
    }

    private static function opens(string $mask, int $close): ?int
    {
        for ($depth=0,$i=$close;$i>=0;--$i) {
            if (strpbrk($mask[$i],')]}')) ++$depth;
            elseif (strpbrk($mask[$i],'([{') && --$depth===0) return $i;
        }
        return null;
    }

    private static function closures(string $code): string
    {
        $mask = RustSource::mask($code);
        if (!preg_match_all('~\blet (\w+) = \{(?=[^{}]*app\.register\(move \|app, args\| \{)~',$mask,$all,PREG_OFFSET_CAPTURE)) return $code;
        // The ones inside another come after its start.
        foreach (array_reverse(array_keys($all[0])) as $i) {
            $new = self::closure($code,RustSource::mask($code),$all[0][$i][1],$all[1][$i][0],strlen($all[0][$i][0]));
            $code = $new ?? $code;
        }
        return $code;
    }

    private static function named(string $name): string
    {
        return '~(?<![\w"])(?<!(?<!\.)\.)'.$name.'\b(?!\s*:(?!:))~';
    }

    // The other name for a value, if nothing in the body has it already.
    private static function renamed(string $body, string $from, string $to): ?string
    {
        if ($from===$to) return $body;
        $mask = RustSource::mask($body);
        if (preg_match('~(?<!\w)(?<!(?<!\.)\.)'.$to.'\b(?!\s*:(?!:)|\()~',$mask)) return null;
        // A function inside has a parameter with that name.
        if (preg_match_all('~\b(?:php|rust)_(?:fn|class)!\(~',$mask,$fns,PREG_OFFSET_CAPTURE)) foreach ($fns[0] as [$text,$at]) {
            $open = strpos($mask,'(',$at+strlen($text));
            if ($open===false) continue;
            if (preg_match('~\b(?:'.$from.'|'.$to.')\b~',substr($mask,$open,RustSource::close($mask,$open)-$open))) return null;
        }
        preg_match_all(self::named($from),$mask,$all,PREG_OFFSET_CAPTURE);
        foreach (array_reverse($all[0]) as [$_,$at]) $body = substr_replace($body,$to,$at,strlen($from));
        return $body;
    }

    private static function closure(string $code, string $mask, int $start, string $name, int $head): ?string
    {
        $open = $start+$head-1;
        $close = RustSource::close($mask,$open);
        if (($mask[$close+1] ?? '')!==';') return null;
        $inner = substr($code,$open+1,$close-$open-1);
        $innerMask = RustSource::mask($inner);
        $takes = $own = [];
        for ($at=0;!preg_match('~\G\s*app\.register\(move \|app, args\| \{~',$innerMask,$m,0,$at);$at=$stop+1) {
            if (!preg_match('~\G\s*let (\w+) = ~',$innerMask,$let,0,$at) || ($stop=self::end($innerMask,$at))===null || $innerMask[$stop]!==';') return null;
            $value = substr($inner,$at+strlen($let[0]),$stop-$at-strlen($let[0]));
            if (preg_match('~\A(\w+)(?:\.clone\(\)|(\.get\(\)))?\z~',$value,$from)) $takes[] = array_filter([$let[0],$let[1],$from[1],$from[2] ?? '']);
            // What only the closure has, as a static variable of PHP, goes before it.
            else {
                $rest = substr($mask,0,$start).substr($mask,$close);
                $as = $let[1];
                while (preg_match('~\b'.$as.'\b~',$rest)) $as .= '_own';
                $own[] = "let $as = $value;";
                $takes[] = [$let[0],$let[1],$as];
            }
        }
        $bodyOpen = $at+strlen($m[0])-1;
        $bodyClose = RustSource::close($innerMask,$bodyOpen);
        if (trim(substr($inner,$bodyClose+1))!==')') return null;
        $body = substr($inner,$bodyOpen+1,$bodyClose-$bodyOpen-1);
        $given = [];
        while (preg_match('~\A\s*let (\w+) = args\.value\('.count($given).'\);~',$body,$p)) {
            $given[] = $p[1];
            $body = substr($body,strlen($p[0]));
        }
        if (preg_match('~\bargs\b(?!!)~',RustSource::mask($body))) return null;

        // Where PHP gets it, with its signature.
        $after = $close+2;
        $limit = self::end($mask,$after);
        for ($end=$after;($stop=self::end($mask,$end))!==null && $mask[$stop]===';';$end=$stop+1);
        $end = $stop ?? strlen($mask);
        $rest = substr($code,$after,$end-$after);
        $restMask = substr($mask,$after,$end-$after);
        if (preg_match('~\blet (?:mut )?'.$name.' = ~',$restMask,$again,PREG_OFFSET_CAPTURE)) {
            $until = self::end($restMask,$again[0][1]) ?? strlen($restMask);
            if (preg_match('~\b'.$name.'\b~',substr($restMask,$again[0][1]+strlen($again[0][0]),$until-$again[0][1]-strlen($again[0][0])))) return null;
            $restMask = substr($restMask,0,$again[0][1]);
        }
        if (preg_match_all('~(?<!\w)(?<!(?<!\.)\.)'.$name.'\b~',$restMask,$uses,PREG_OFFSET_CAPTURE)!==1) return null;
        $use = $uses[0][0][1];
        $found = false;
        foreach (['~php_fn!\((static )?\(~','~php_fn!\(static \((\w+)(?: _+)?\) => php_fn!\((static )?\(~'] as $kind=>$pattern) {
            if (!preg_match_all($pattern,substr($restMask,0,$use),$fns,PREG_OFFSET_CAPTURE|PREG_SET_ORDER)) continue;
            foreach (array_reverse($fns) as $fn) {
                // A masked literal is underscores.
                $from = $fn[0][1];
                $list = $from+strlen($fn[0][0])-1;
                $listEnd = RustSource::close($restMask,$list);
                $call = $kind ? $fn[1][0] : $name;
                if (!preg_match('~\G\s*=>\s*'.$call.'\s*\.apply\(\s*args!\[~',$restMask,$apply,0,$listEnd+1)) continue;
                $argsOpen = $listEnd+strlen($apply[0]);
                $argsEnd = RustSource::close($restMask,$argsOpen);
                if (!preg_match($kind ? '~\G\s*\)\s*\)\s*\)\s*\.apply\(\s*args!\[\s*&'.$name.'\s*\]\s*\)~' : '~\G\s*\)\s*\)~',$restMask,$tail,0,$argsEnd+1)) continue;
                $to = $argsEnd+1+strlen($tail[0]);
                if ($use<$from || $use>$to) continue;
                $static = ($fn[$kind+1][0] ?? '')!=='';
                $found = true;
                break 2;
            }
        }
        if (!$found) {
            // The pattern of the second form has a literal, which the mask hides.
            return null;
        }
        $between = substr($restMask,0,$from);
        // The line of the use itself declares its name after it.
        $done = substr($between,0,(int)strrpos($between,';'));
        for ($depth=0,$i=0;$i<$from;++$i) if ($restMask[$i]==='{') ++$depth; elseif ($restMask[$i]==='}') --$depth;
        if ($depth) return null;
        $signature = RustSource::split(substr($rest,$list+1,$listEnd-$list-1));
        $passed = RustSource::split(substr($rest,$argsOpen+1,$argsEnd-$argsOpen-1));
        if ($signature===['']) $signature = [];
        if ($passed===['']) $passed = [];
        if (count($signature)!==count($passed) || count($given)>count($signature)) return null;

        // The names of the signature in the body.
        foreach ($signature as $i=>$parameter) {
            if (!preg_match('~\A(&?)(\w+)( "[^"]*")?(.*)\z~s',$parameter,$p)) return null;
            if ($passed[$i]!==($p[1] ? "shared_value(&$p[2])" : "&$p[2]")) return null;
            if (!isset($given[$i])) return null;
            $local = $given[$i];
            if ($p[1]) {
                $body = preg_replace('~\b'.$local.'\.attr\("value"\)\.now\(\)~',"$local.get()",$body);
                $body = preg_replace('~\b'.$local.'\.set_attr\("value", &?((?:[^()]|\((?1)\))*)\)\.now\(\);~',"$local.set($1);",$body);
                $body = str_replace("$local.attr(\"value\")","$local.get()",$body);
                $left = preg_replace('~\b'.$local.'\.(?:get|set|clone)\(~','',RustSource::mask($body));
                if (preg_match('~(?<=\W)use \([^)]*\b'.$local.'\b|\b'.$local.'\b(?!\.)~',$left,$l) && !preg_match('~\Ause~',$l[0])) return null;
            }
            if ($local[0]==='_' || !preg_match('~\b'.$local.'\b~',RustSource::mask($body))) continue;
            $new = self::renamed($body,$local,$p[2]);
            if ($new!==null) { $body = $new; continue; }
            if (preg_match('~(?<!\w)(?<!(?<!\.)\.)'.$local.'\b~',implode(' ',array_column($takes,1)))) return null;
            $signature[$i] = $p[1].$local.($p[3]!=='' ? $p[3] : ' "'.self::camel($p[2]).'"').$p[4];
        }
        $names = array_map(static fn($parameter)=>preg_match('~\A&?(\w+)~',$parameter,$p) ? $p[1] : '',$signature);
        $used = [];
        foreach ($takes as $take) {
            [,$local,$source] = $take;
            $bodyMask = RustSource::mask($body);
            if ($local==='checks' || !preg_match('~(?<!\w)(?<!(?<!\.)\.)'.$local.'\b~',$bodyMask)) continue;
            // It must be the same value where the closure goes.
            if (preg_match('~\blet (?:mut )?'.$source.'\b|(?<!\w)(?<!(?<!\.)\.)'.$source.'(?: [-+]?= |\.push)~',$done)) return null;
            // `$rows` in the closure is another one when it declares its own: `use (rows as rows_2)`.
            $new = in_array($source,$names,true) ? null : self::renamed($body,$local,$source);
            $body = $new ?? $body;
            $as = $new===null ? $local : $source;
            $declared = array_values(array_filter($own,static fn($line)=>str_starts_with($line,"let $source = ")))[0] ?? null;
            $declared = $declared!==null ? substr($declared,strlen("let $source = ")) : (preg_match_all('~\blet (?:mut )?'.$source.' = ([^;]{0,300})~',substr($code,0,$start),$sets) ? end($sets[1]) : '');
            // A closure that writes its own copy declares it again: `let count = Shared::new(count.clone());`.
            $again = preg_match('~\blet '.$as.' = Shared::new\(~',$body);
            $shared = !isset($take[3]) && (str_starts_with($declared,'Shared::new(') || str_contains($declared,'|| Shared::new(') ||
                !$again && preg_match('~\b'.$as.'\.(?:get\(\)|set\(|borrow)|\buse \([^)]*&'.$as.'\b~',$body));
            if ($shared && !$again) {
                $body = preg_replace('~\b'.$as.'\.set\('.$as.'\.get\(\)\.after\((-?)(\d+)\)\?\);~',"$as $1= $2;",$body);
                $body = str_replace(["$as = 1;"],["$as += 1;"],$body);
            }
            $used[] = ($shared ? '&' : '').$source.($as===$source ? '' : " as $as");
        }
        $bodyMask = RustSource::mask($body);
        if (preg_match('~\bchecks\b~',$bodyMask)) $used[] = 'checks';
        $app = preg_match('~(?<!\w)(?<!(?<!\.)\.)app\b(?!\s*:(?!:))~',$bodyMask) ? 'app, ' : '';
        $body = preg_replace('~(\A|[;}\s])\s*Ok\(Null\)\s*\z~','$1',$body);
        $new = "rust_fn!($app".($static ? 'static ' : '').'('.implode(', ',$signature).')'.($used ? ' use ('.implode(', ',$used).')' : '').' {'.
            (trim($body)==='' ? '' : "\n".trim($body)."\n").'})';

        $own = $own ? implode("\n",$own)."\n" : '';
        // In a macro of PHP it keeps its name, and rustfmt can read it.
        $statement = max(strrpos($between,';'),strrpos($between,'}'));
        $lead = substr($between,(int)$statement);
        $inside = false;
        for ($depth=0,$i=strlen($lead)-1;$i>=0;--$i) {
            if (strpbrk($lead[$i],')]}')) ++$depth;
            elseif (strpbrk($lead[$i],'([{')) {
                if ($depth) --$depth;
                elseif (preg_match('~(?<!args)(?<!list)!\z~',substr($lead,0,$i))) $inside = true;
            }
        }
        if ($inside) {
            $as = ($rest[$to] ?? '')==='.' ? $name : "&$name";
            return substr($code,0,$start).$own."let $name = $new;".substr($rest,0,$from).$as.substr($rest,$to).substr($code,$end);
        }
        return substr($code,0,$start).$own.ltrim(substr($rest,0,$from)).$new.substr($rest,$to).substr($code,$end);
    }

    private static function camel(string $name): string
    {
        return preg_replace_callback('~(?<=[a-z0-9])_([a-z0-9])~',static fn($m)=>strtoupper($m[1]),$name);
    }
}
