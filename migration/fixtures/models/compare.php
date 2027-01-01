<?php
// compare.php RUST PHP PHP...: the rows that Rust left against those of PHP, column by column. What changes
// from one run of PHP to another is random: there only whether it is null and its type count. In a JSON that is so
// value by value, whatever the order of its keys.
// An object is its keys and one more: it is never equal to a list.
$plain = static function (mixed $one) use (&$plain): mixed {
    return is_object($one) ? ['{}'=>true]+array_map($plain, (array)$one) : (is_array($one) ? array_map($plain, $one) : $one);
};
$read = static fn(string $file)=>array_map(static fn($rows)=>array_map(static fn($row)=>array_map($plain, (array)$row), $rows), (array)json_decode(file_get_contents($file)));
// The patterns that the factories of the fixture give to a column: where every run of PHP fits one, Rust does too.
$shapes = ['code'=>['/^[1-9]\d\d$/','/^[1-9]\d{3}$/'],'label'=>['/^[0-9a-z][a-z]\d[1-9]$/'],'name'=>['/^[0-9a-f]{13}$/'],'color'=>['/^#[0-9a-f]{6}$/i']];
[$rust, $php, $others] = [$read($argv[1]),$read($argv[2]),array_map($read, array_slice($argv, 3))];
$wrong = []; $count = $random = 0;
// What differs, as `path: ... in PHP and ... in Rust`.
$compare = static function (mixed $value, mixed $found, array $runs, string $path) use (&$compare, &$random, &$wrong, $shapes): void {
    if ($found===$value) return;
    $loose = array_filter($runs, static fn($one)=>$one!==$value)!==[];
    if (is_array($value) && is_array($found) && array_is_list($value)===array_is_list($found)) {
        $keys = static function (array $one): array { $all = array_keys($one); sort($all); return $all; };
        if ($keys($value)===$keys($found)) {
            foreach ($value as $key=>$one) $compare($one, $found[$key], array_map(static fn($run)=>is_array($run) ? $run[$key] ?? null : null, $runs), "$path.$key");
            return;
        }
        // A list or an object whose size is random itself.
        if ($loose && array_filter($runs, static fn($one)=>!is_array($one) || $keys($one)!==$keys($value))) { $random++; return; }
    } elseif ($loose && get_debug_type($found)===get_debug_type($value) && !is_array($value)) {
        $fits = static fn(string $shape, array $all)=>array_all($all, static fn($one)=>preg_match($shape, (string)$one)===1);
        $asked = array_filter($shapes[substr((string)strrchr($path, ' '), 1)] ?? [], static fn($shape)=>$fits($shape, [$value,...$runs]));
        if (array_all($asked, static fn($shape)=>$fits($shape, [$found]))) { $random++; return; }
    }
    $wrong[] = "$path: ".json_encode($value).' in PHP and '.json_encode($found).' in Rust';
};
foreach ($php+$rust as $table=>$_) {
    if (count($php[$table] ?? [])!==count($rust[$table] ?? [])) { $wrong[] = "$table: ".count($php[$table] ?? []).' rows in PHP and '.count($rust[$table] ?? []).' in Rust'; continue; }
    foreach ($php[$table] ?? [] as $at=>$row) foreach ($row as $column=>$value) {
        $count++;
        $compare($value, $rust[$table][$at][$column] ?? null, array_map(static fn($other)=>$other[$table][$at][$column] ?? null, $others), "$table row $at, $column");
    }
}
echo implode("\n", $wrong), $wrong ? "\n" : '', $count, ' values in ', count($php), ' tables, ', $random, " random\n";
exit($wrong ? 1 : 0);
