<?php
declare(strict_types=1);

// The tables and the rows of a database of SQLite, MySQL or MariaDB as SQL, for the application in Rust: what
// pg_dump gives of PostgreSQL. From the application's folder, with the environment that names the database.
require getcwd().'/vendor/autoload.php';
$app = require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
$pdo = Illuminate\Support\Facades\DB::connection()->getPdo();
$driver = Illuminate\Support\Facades\DB::connection()->getDriverName();
$name = static fn (string $name): string => $driver === 'sqlite' ? '"'.str_replace('"', '""', $name).'"' : '`'.str_replace('`', '``', $name).'`';
$tables = $driver === 'sqlite'
    ? $pdo->query("select name, sql from sqlite_master where type = 'table' and name not like 'sqlite_%' and name <> 'migrations' order by rowid")->fetchAll(PDO::FETCH_NUM)
    : array_map(static fn ($table) => $pdo->query('show create table '.$name($table))->fetch(PDO::FETCH_NUM),
        array_values(array_diff($pdo->query("select table_name from information_schema.tables where table_schema = database() and table_type = 'BASE TABLE' order by table_name")->fetchAll(PDO::FETCH_COLUMN), ['migrations'])));
if ($driver !== 'sqlite') echo "SET FOREIGN_KEY_CHECKS=0;\n";
foreach ($tables as [$table, $sql]) echo $sql, ";\n";
foreach ($tables as [$table]) {
    foreach ($pdo->query('select * from '.$name($table), PDO::FETCH_ASSOC) as $row) {
        echo 'INSERT INTO ', $name($table), ' (', implode(', ', array_map($name, array_keys($row))), ') VALUES (',
            implode(', ', array_map(static fn ($value) => match (true) { $value === null => 'NULL', is_int($value), is_float($value) => (string) $value, default => $pdo->quote((string) $value) }, $row)), ");\n";
    }
}
if ($driver === 'sqlite') foreach ($pdo->query("select sql from sqlite_master where type in ('index','trigger','view') and sql is not null order by rowid")->fetchAll(PDO::FETCH_COLUMN) as $sql) echo $sql, ";\n";
if ($driver !== 'sqlite') echo "SET FOREIGN_KEY_CHECKS=1;\n";
