<?php
declare(strict_types=1);

// What the server has, for a run that keeps what it wrote before: databases.php DRIVER TEMPLATE [SUITE]. It says
// "there" or "missing" of the template, and of the suite's database "tables", "empty" or "missing". Without the
// application, whose start would cost every run more than the question.
[, $driver, $template] = $argv;
$suite = $argv[3] ?? null;
$env = static fn (string $name, string $default): string => (string) getenv($name) !== '' ? (string) getenv($name) : $default;
$pgsql = $driver === 'pgsql';
$connect = static fn (string $database): PDO => new PDO(
    ($pgsql ? 'pgsql' : 'mysql').":host={$env('DB_HOST', '127.0.0.1')};port={$env('DB_PORT', $pgsql ? '5432' : '3306')}".($database === '' ? '' : ";dbname=$database"),
    $env('DB_USERNAME', $pgsql ? 'postgres' : 'root'), $env('DB_PASSWORD', ''), [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION],
);
$has = static function (PDO $server, string $sql, string $name): bool {
    $query = $server->prepare($sql);
    $query->execute([$name]);

    return $query->fetchColumn() !== false;
};
try {
    $server = $connect($pgsql ? 'postgres' : '');
    if ($suite === '--drop-template') {
        if (! preg_match('/^lt_app_[0-9a-f]{32}$/D', $template)) throw new InvalidArgumentException('Expected a generated template database');
        $server->exec($pgsql ? "DROP DATABASE IF EXISTS \"$template\" WITH (FORCE)" : "DROP DATABASE IF EXISTS `$template`");
        exit(0);
    }
    $database = $pgsql ? 'select 1 from pg_database where datname = ?' : 'select 1 from information_schema.schemata where schema_name = ?';
    echo $has($server, $database, $template) ? 'there' : 'missing', "\n";
    if ($suite === null) exit(0);
    if (! $has($server, $database, $suite)) exit("missing\n");
    // PostgreSQL tells the tables of the connection's own database alone.
    $any = $pgsql
        ? $has($connect($suite), "select 1 from pg_tables where schemaname not in ('pg_catalog', 'information_schema', 'laravel_test') and ? <> '' limit 1", $suite)
        : $has($server, "select 1 from information_schema.tables where table_schema = ? and table_type = 'BASE TABLE' limit 1", $suite);
    echo $any ? 'tables' : 'empty', "\n";
} catch (PDOException $error) {
    fwrite(STDERR, $error->getMessage()."\n");
    exit(1);
}
