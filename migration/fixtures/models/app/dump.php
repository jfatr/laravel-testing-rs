<?php
// Every row of every table of the fixture, as JSON: schema.table => its rows, in order.
use Illuminate\Support\Facades\DB;

require __DIR__.'/vendor/autoload.php';
(require __DIR__.'/bootstrap/app.php')->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
$rows = [];
foreach (['central','tenant'] as $name) {
    $connection = DB::connection($name);
    $tables = match ($connection->getDriverName()) {
        'pgsql'=>$name==='central' ? $connection->select("select table_schema as s, table_name as t from information_schema.tables where table_schema not in ('pg_catalog','information_schema')") : [],
        'sqlite'=>$connection->select("select schema as s, name as t from pragma_table_list where type='table' and name not like 'sqlite_%'"),
        default=>$connection->select('select table_schema as s, table_name as t from information_schema.tables where table_schema in (database()'.($name==='central' ? ",'billing'" : '').')'),
    };
    foreach ($tables as $table) {
        $found = array_map(static fn($row)=>array_map(static function (mixed $value): mixed {
            // What is encrypted is another text each time.
            if (is_string($value) && str_starts_with($value, 'eyJpdiI6')) $value = Illuminate\Support\Facades\Crypt::decryptString($value);
            // laravel-rust writes a date in SQLite as 2026-03-31T10:20:30+00:00: report.json says so.
            if (is_string($value) && preg_match('/^(\d{4}-\d\d-\d\d)T(\d\d:\d\d:\d\d)\+00:00$/', $value, $at)) return "$at[1] $at[2]";
            // The spaces and the order of the keys of a JSON are not its value.
            $json = is_string($value) && preg_match('/^[\[{]/', $value) ? json_decode($value, true) : null;
            if (is_array($json)) { $sort = static function (array &$one) use (&$sort): void { if (!array_is_list($one)) ksort($one); foreach ($one as &$inner) if (is_array($inner)) $sort($inner); }; $sort($json); }
            return $json ?? $value;
        }, (array)$row), $connection->table("$table->s.$table->t")->get()->all());
        usort($found, static fn($a, $b)=>isset($a['id']) ? $a['id']<=>$b['id'] : strcmp(json_encode($a), json_encode($b)));
        $rows["$name $table->s.$table->t"] = $found;
    }
}
ksort($rows);
echo json_encode($rows, JSON_THROW_ON_ERROR|JSON_PRETTY_PRINT|JSON_UNESCAPED_UNICODE|JSON_UNESCAPED_SLASHES), "\n";
