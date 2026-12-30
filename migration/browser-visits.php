<?php
declare(strict_types=1);

// When a page opens. Pest's visit() opens nothing: the browser goes there at the first step or check of the page, and
// finds what the test did in between. Rust opens it where the test calls visit(), so its lines go down to that place.
trait BrowserLateVisits
{
    // $lines: the Rust of a test. $symbols: what each binding of PHP does.
    private static function lateVisits(array $lines, array $symbols, int $line): array
    {
        [$code,,$written] = self::withoutTexts(implode("\n",$lines));
        $rows = explode("\n",$code);
        $isMoved = false;
        for ($i = count($rows)-1; $i>=0; --$i) {
            if (!preg_match('/^\s*let page = browser\.visit\w*\(/',$rows[$i]) || !str_contains($rows[$i+1] ?? '','let _pest_desktop')) continue;
            $at = null;
            $depth = 0;
            $isEnd = true;
            for ($begin = $j = $i+2; $j<count($rows); ++$j) {
                if ($depth===0) $begin = $j;
                // Another visit takes the name of the page that nothing looked at.
                if (preg_match('/^\s*let page = (browser\.visit.*)$/D',$rows[$j],$next) && !preg_match('/\b(?:page|_pest_desktop)\b/',$next[1])) {
                    // In a block, only some runs have the other one.
                    if ($depth>0) throw new DomainException("line $line a page that nothing looks at before a block opens another");
                    break;
                }
                if (preg_match('/\b(?:page|_pest_desktop)\b/',$rows[$j])) { $at = $begin; break; }
                $depth += preg_match_all('/[{(\[]/',$rows[$j])-preg_match_all('/[})\]]/',$rows[$j]);
                if ($depth<0) { $isEnd = false; break; }
            }
            if ($at===null) {
                // Nothing looks at the page: Pest never opens it.
                if (!$isEnd) continue;
                array_splice($rows,$i,2);
                $isMoved = true;
                continue;
            }
            // if (calls PHP) { looks at the page }: PHP answers first, and then the page opens.
            if (preg_match('/^(\s*)if \(\{$/',$rows[$at],$indent) && ($head=self::closes($rows,$at))!==null && $head<$j && preg_match('/^\s*\}\)\.truthy\(\) \{$/',$rows[$head])) {
                $name = "_before_$at";
                $rows[$at] = "$indent[1]let $name = ({";
                $rows[$head] = "$indent[1]});";
                array_splice($rows,$head+1,0,["$indent[1]if $name.truthy() {"]);
                $at = $head+1;
                ++$j;
            }
            // In a block, the page opens before it if the block does nothing until it looks. If not, it opens in the block, and
            // nothing out of it can look at it.
            while (!self::isQuiet(array_slice($rows,$at,$j-$at),$symbols)) {
                $header = $at;
                while ($header<$j && !str_ends_with(rtrim($rows[$header]),'{')) ++$header;
                $close = $header<$j ? self::closes($rows,$header) : null;
                // The block of a whole function is there only to be shared: its lines do the same without it.
                $isFunction = $close!==null && $header===$at && preg_match('/^(\s*let _given_\w+: Value = )\{\s*$/',$rows[$header],$given)
                    && preg_match('/^\s*(\w+) \};$/D',$rows[$close],$gives);
                if ($isFunction) {
                    $rows[$header] = '';
                    $rows[$close] = "$given[1]$gives[1];";
                }
                $isBlock = $close!==null && $close>$j && preg_match("/^\\s*(?:let _given_\\w+: Value = '_given_\\w+: |let _failure_\\d+ = catch_case\\(async |if [\\w().]+ )\\{\\s*$/",$rows[$header]) && $header===$at;
                if (!$isFunction && (!$isBlock || array_any(array_slice($rows,$close),static fn($row)=>preg_match('/\b(?:page|_pest_desktop)\b/',$row)===1)))
                    throw new DomainException("line $line a page that opens inside of a block");
                // The first statement of the block that looks at the page.
                $depth = 0;
                for ($at = $k = $header+1; $k<=$j; ++$k) {
                    if ($depth===0) $at = $k;
                    $depth += preg_match_all('/[{(\[]/',$rows[$k])-preg_match_all('/[})\]]/',$rows[$k]);
                }
            }
            if (!str_contains(implode("\n",array_slice($rows,$i+2,$at-$i-2)),'app.call(')) continue;
            $visit = array_splice($rows,$i,2);
            array_splice($rows,$at-2,0,$visit);
            $isMoved = true;
        }
        if (!$isMoved) return $lines;
        return explode("\n",preg_replace_callback('/@(\d+)@/',static fn($m)=>$written[(int)$m[1]],implode("\n",$rows)));
    }

    // Whether PHP does nothing here that a page could show. What pulls the rows of a loop only reads them.
    private static function isQuiet(array $rows, array $symbols): bool
    {
        foreach ($rows as $row) if (!str_contains($row,'[pull.clone()]') && preg_match_all('/\bapp\.call\((\d+),/',$row,$calls))
            foreach ($calls[1] as $id) if (!self::readsOnly(substr($symbols[(int)$id] ?? '',1))) return false;
        return true;
    }

    // The row that closes what this one opens.
    private static function closes(array $rows, int $from): ?int
    {
        $depth = 1;
        for ($i = $from+1; $i<count($rows); ++$i) {
            preg_match_all('/[{}]/',$rows[$i],$braces);
            foreach ($braces[0] as $brace) if (($depth += $brace==='{' ? 1 : -1)===0) return $i;
        }
        return null;
    }

    // The role adapter is for the whole test, also when its first sign-in is inside of a block.
    private static function hoistRoles(array $lines): array
    {
        $roles = array_filter($lines,static fn($line)=>str_starts_with(ltrim($line),'mod browser_roles {'));
        if (!$roles) return $lines;
        $at = array_key_first($roles);
        $code = self::withoutTexts(implode("\n",array_slice($lines,0,$at)))[0];
        if (preg_match_all('/\{/',$code)===preg_match_all('/\}/',$code)) return $lines;
        return [$lines[$at],...array_values(array_diff_key($lines,$roles))];
    }

    // A property, a value that only has its type checked, the clock or a text as JSON: a wait that starts once the page is open.
    private static function readsOnly(string $symbol): bool
    {
        return preg_match('/^(?:\$args\[0\](?:->\w+)+|\(static fn\([^$]*\$v\) => \$v\)\(\$args\[0\]\)|\$args\[0\]\[\$args\[1\]\]|iteration\(\$args\[0\]\)|\\\\?(?:count|array_values|array_keys)\(\$args\[0\]\)|context\(\)|\\\\?(?:microtime|hrtime|time)\((?:\$args\[0\])?\)|\\\\?json_encode\(\$args\[0\](?:, \$args\[1\])?\)|contextAssertions\(\)|\(contextAssertions\(\) - \$args\[0\]\))$/D',$symbol)===1;
    }
}
