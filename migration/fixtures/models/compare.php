<?php
// compare.php RUST PHP PHP...: the rows that Rust left against those of PHP, column by column. What changes
// from one run of PHP to another is random: there only whether it is null and its type count.
[$rust, $php, $others] = [json_decode(file_get_contents($argv[1]), true),json_decode(file_get_contents($argv[2]), true),array_map(static fn($file)=>json_decode(file_get_contents($file), true), array_slice($argv, 3))];
$wrong = []; $count = $random = 0;
foreach ($php+$rust as $table=>$_) {
    if (count($php[$table] ?? [])!==count($rust[$table] ?? [])) { $wrong[] = "$table: ".count($php[$table] ?? []).' rows in PHP and '.count($rust[$table] ?? []).' in Rust'; continue; }
    foreach ($php[$table] ?? [] as $at=>$row) foreach ($row as $column=>$value) {
        $count++;
        $found = $rust[$table][$at][$column] ?? null;
        if ($found===$value) continue;
        $loose = array_filter($others, static fn($other)=>($other[$table][$at][$column] ?? null)!==$value)!==[];
        if ($loose && get_debug_type($found)===get_debug_type($value)) { $random++; continue; }
        $wrong[] = "$table row $at, $column: ".json_encode($value).' in PHP and '.json_encode($found).' in Rust';
    }
}
echo implode("\n", $wrong), $wrong ? "\n" : '', $count, ' values in ', count($php), ' tables, ', $random, " random\n";
exit($wrong ? 1 : 0);
