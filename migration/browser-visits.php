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
                if (self::leavesPage($rows[$j])) {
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
            if ($isOnDemand = self::mayNotRun($rows,$at,$j)) {
                $rows = self::opensOnDemand($rows,$i,$symbols,$line);
                $isMoved = true;
                continue;
            }
            $plain = $rows;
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
                if (!$isFunction && (!$isBlock || array_any(array_slice($rows,$close),static fn($row)=>preg_match('/\b(?:page|_pest_desktop)\b/',$row)===1))) {
                    $isOnDemand = true;
                    break;
                }
                // The first statement of the block that looks at the page.
                $depth = 0;
                for ($at = $k = $header+1; $k<=$j; ++$k) {
                    if ($depth===0) $at = $k;
                    $depth += preg_match_all('/[{(\[]/',$rows[$k])-preg_match_all('/[})\]]/',$rows[$k]);
                }
            }
            if ($isOnDemand) {
                $rows = self::opensOnDemand($plain,$i,$symbols,$line);
                $isMoved = true;
                continue;
            }
            if (!preg_match('/\bapp\.call\(|\bskip_case\(/',implode("\n",array_slice($rows,$i+2,$at-$i-2)))) continue;
            $visit = array_splice($rows,$i,2);
            array_splice($rows,$at-2,0,$visit);
            $isMoved = true;
        }
        if (!$isMoved) return $lines;
        return explode("\n",preg_replace_callback('/@(\d+)@/',static fn($m)=>$written[(int)$m[1]],implode("\n",$rows)));
    }

    // Another page takes the name here. The address that it goes to can still be of the one before.
    private static function leavesPage(string $row): bool
    {
        return preg_match('/^\s*let page = (browser\.visit.*)$/D',$row,$next)===1 && preg_match('/\b(?:page|_pest_desktop)\b/',$next[1])!==1 ||
            preg_match('/^\s*let (?:mut _open_\d+ = None;|\(page, _pest_desktop\) = _page_)/',$row)===1;
    }

    // What is open when row $to looks at the page, of what the statement at $from opens: each `{`, `(` or `[` with its row, what
    // is before it there, and the statement that is being read inside of it.
    private static function opened(array $rows, int $from, int $to): array
    {
        $open = [];
        for ($i = $from; $i<=$to; ++$i) {
            preg_match_all('/[{}()\[\]]|\b(?:page|_pest_desktop)\b/',$rows[$i],$marks,PREG_OFFSET_CAPTURE);
            foreach ($marks[0] as [$mark,$at]) {
                if (str_contains('{([',$mark)) $open[] = [$mark,$i,substr($rows[$i],0,$at)];
                elseif (str_contains('})]',$mark)) array_pop($open);
                elseif ($i===$to) return [...$open,['',$i,substr($rows[$i],0,$at)]];
            }
        }
        return $open;
    }

    // Whether some run of the statement at $from does not do the first look at the page, in row $to.
    private static function mayNotRun(array $rows, int $from, int $to): bool
    {
        if (preg_match('/^\s*else\b/',$rows[$from])) return true;
        foreach (self::opened($rows,$from,$to) as [$mark,$row,$before]) {
            // Its first turn always runs, up to where it can leave.
            if ($mark==='{' && $row<$to && preg_match("/^\\s*(?:'\\w+: )?loop $/D",$before) && !preg_grep('/\b(?:break|continue|return)\b/',array_slice($rows,$row+1,$to-$row-1))) continue;
            // A step is one row: what it has inside is of the step, except what a condition of PHP decides.
            if ($row===$to) {
                if (self::isDecided($before)) return true;
            } elseif ($mark==='{' && (!preg_match("/(?:\\(|'_given_\\w+: |let _given_\\w+: Value = |let _limited_\\d+ = |\\b(?:catch_case|try_page|Box::pin)\\(async )$/D",$before) ||
                // `({` is also the right side of && and ||, and the condition of an `else if`.
                preg_match('/&&|\|\||\belse\b|=>/',$before))) return true;
        }
        return false;
    }

    private static function isDecided(string $before): bool
    {
        return preg_match('/\.truthy\(\)\)*\s*(?:&&|\|\||\{)|\bNull => /',$before)===1;
    }

    // The page of the visit at $at opens before the first look of each block that has one, if no other opened it: as the
    // `??=` of Pest, and only in the runs that look.
    private static function opensOnDemand(array $rows, int $at, array $symbols, int $line): array
    {
        $refuse = static fn() => throw new DomainException("line $line a page that opens inside of a block");
        preg_match('/^(\s*)let page = (browser\.visit\w*)\((.*)\)\.await;$/D',$rows[$at],$visit) || $refuse();
        [,$indent,$method,$address] = $visit;
        $first = [];
        // The address is of visit(), and its value can be taken once.
        if (!preg_match('/^@\d+@$/D',$address)) {
            $first[] = "{$indent}let _address_$at = ($address).to_owned();";
            $address = "&_address_$at";
        }
        $first[] = "{$indent}let mut _open_$at = None;";
        $opening = ["{$indent}if _open_$at.is_none() {",$indent."let page = $method($address).await;",$rows[$at+1],
            "{$indent}_open_$at = Some((page, _pest_desktop));","$indent}","{$indent}let (page, _pest_desktop) = _open_$at.clone().ok_or(\"the page\")?;"];
        $places = [];
        // Of each bracket that is open: its row, what is before it there, its statement, and whether the page has its name inside.
        $open = [['{',$at,'',$at+2,false]];
        for ($i = $at+2; $i<count($rows); ++$i) {
            $top = array_key_last($open);
            if ($open[$top][0]==='{' && !preg_match('/^\s*(?:else\b|[})\].?])/',$rows[$i])) $open[$top][3] = $i;
            if (self::leavesPage($rows[$i])) {
                if ($top>0) throw new DomainException("line $line a page that nothing looks at before a block opens another");
                break;
            }
            preg_match_all('/[{}()\[\]]|\b(?:page|_pest_desktop)\b/',$rows[$i],$marks,PREG_OFFSET_CAPTURE);
            foreach ($marks[0] as [$mark,$offset]) {
                $before = substr($rows[$i],0,$offset);
                if (str_contains('{([',$mark)) $open[] = [$mark,$i,$before,$i,false];
                elseif (str_contains('})]',$mark)) {
                    array_pop($open);
                    if (!$open) break 2;
                } elseif (!array_any($open,static fn($one)=>$one[4])) {
                    // A closure that moves would take the page with it.
                    $in = array_find_key(array_reverse($open,true),static fn($one)=>$one[0]==='{' && $one[1]<$i && !str_contains($one[2],'async move'));
                    [,,$header,$statement] = $open[$in];
                    // No place for a statement: an arm without a block, or a condition that only some runs reach.
                    if (preg_match('/\bmatch\b[^{]*$/D',$header) || preg_match('/^\s*else\b/',$rows[$statement]) || self::isDecided($before) ||
                        !self::isQuiet(array_slice($rows,$statement,$i-$statement),$symbols)) $refuse();
                    $places[] = $statement;
                    $open[$in][4] = true;
                }
            }
        }
        // From the last one: an outer statement can be found after an inner one.
        rsort($places);
        foreach ($places as $place) array_splice($rows,$place,0,$opening);
        array_splice($rows,$at,2,$first);
        return $rows;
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
