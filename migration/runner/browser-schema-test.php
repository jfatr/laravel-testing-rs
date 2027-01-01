<?php
declare(strict_types=1);

/**
 * What browser-schema.php writes of a database of SQLite makes the same rows in another one.
 *
 * usage: php browser-schema-test.php AUTOLOAD, of a project with Laravel
 */
$autoload = realpath($argv[1] ?? '');
if (!$autoload) {
    fwrite(STDERR, "usage: php browser-schema-test.php AUTOLOAD\n");
    exit(2);
}
$dir = sys_get_temp_dir().'/browser-schema-'.bin2hex(random_bytes(6));
foreach (['vendor', 'bootstrap/cache', 'config'] as $folder) mkdir("$dir/$folder", 0700, true);
try {
    file_put_contents("$dir/vendor/autoload.php", '<?php return require '.var_export($autoload, true).';');
    file_put_contents("$dir/bootstrap/app.php", '<?php return Illuminate\Foundation\Application::configure(basePath: dirname(__DIR__))->withExceptions()->withMiddleware()->create();');
    file_put_contents("$dir/config/database.php", '<?php return ["default" => "sqlite", "connections" => ["sqlite" => ["driver" => "sqlite", "database" => dirname(__DIR__)."/one.sqlite", "prefix" => ""]]];');
    $open = static fn (string $name): PDO => new PDO("sqlite:$dir/$name.sqlite", options: [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
    $one = $open('one');
    $one->exec('CREATE TABLE "it\'s" (id integer primary key autoincrement, n real, total real generated always as (n * 2) virtual, kept real generated always as (n * 3) stored, file blob, name text);
        CREATE TABLE plain (id integer primary key, name text);
        CREATE TABLE migrations (id integer primary key autoincrement, migration text);
        CREATE INDEX names ON plain (name);');
    $row = $one->prepare('INSERT INTO "it\'s" (n, file, name) VALUES (CAST(? AS REAL), ?, ?)');
    foreach ([['1700000000.123456', "\x00\xff'", "it's"], ['0.1', null, "a\0b"], ['9e999', '', "two\nlines"], [null, 'x', null]] as [$number, $file, $name]) {
        $row->bindValue(1, $number);
        $row->bindValue(2, $file, PDO::PARAM_LOB);
        $row->bindValue(3, $name);
        $row->execute();
    }
    $one->exec('INSERT INTO "it\'s" (id) VALUES (100); DELETE FROM "it\'s" WHERE id = 100; INSERT INTO plain (name) VALUES (\'Ada\'); INSERT INTO migrations (migration) VALUES (\'first\')');

    $schema = static function (array $arguments, array $env = []) use ($dir): array {
        $env += ['APP_ENV' => 'testing', 'DB_DATABASE' => dirname(realpath("$dir/config")).'/one.sqlite'];
        $process = proc_open([PHP_BINARY, __DIR__.'/browser-schema.php', ...$arguments], [1 => ['pipe', 'w'], 2 => ['file', "$dir/errors", 'w']], $pipes, $dir, $env + getenv());
        $sql = stream_get_contents($pipes[1]);
        return [proc_close($process), $sql, file_get_contents("$dir/errors")];
    };
    [$status, $sql, $errors] = $schema([]);
    if ($status !== 0) throw new RuntimeException("browser-schema.php failed: $errors");
    $two = $open('two');
    // The application in Rust has the table of its own migrations.
    $two->exec('CREATE TABLE migrations (id integer primary key autoincrement, migration text); INSERT INTO migrations (migration) VALUES (\'own\')');
    $two->exec($sql);

    $rows = static fn (PDO $pdo): array => [
        $pdo->query('SELECT id, n, total, kept, file, hex(name) AS name, typeof(n) AS of_n, typeof(file) AS of_file, typeof(name) AS of_name FROM "it\'s" ORDER BY id')->fetchAll(PDO::FETCH_ASSOC),
        $pdo->query('SELECT * FROM plain')->fetchAll(PDO::FETCH_ASSOC),
        $pdo->query("SELECT name, sql FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' AND name <> 'migrations' ORDER BY name")->fetchAll(PDO::FETCH_ASSOC),
    ];
    if ($rows($one) !== $rows($two)) throw new RuntimeException("The rows are others:\n$sql");
    foreach ([[$one, 2], [$two, 2]] as [$pdo, $next]) {
        $pdo->exec('INSERT INTO "it\'s" (n) VALUES (1); INSERT INTO migrations (migration) VALUES (\'next\')');
        if ((int) $pdo->query('SELECT max(id) FROM "it\'s"')->fetchColumn() !== 101) throw new RuntimeException('The next key is another one');
        if ((int) $pdo->query('SELECT max(id) FROM migrations')->fetchColumn() !== $next) throw new RuntimeException('The keys of another table changed');
    }
    // It writes only on the database that it is given: a cached configuration can name the one of development.
    $refused = static function (string $message, string $mode, array $env = []) use ($schema): void {
        [$status, $said, $errors] = $schema([$mode], $env);
        if ($status !== 1 || $said !== '' || !str_contains($errors, $message)) throw new RuntimeException("$mode was not refused: $status $said$errors");
    };
    if ($schema(['check'])[0] !== 0) throw new RuntimeException('The database of the configuration was refused');
    $refused('Refusing unexpected database configuration', 'check', ['DB_DATABASE' => "$dir/two.sqlite"]);
    $refused('Refusing unexpected database configuration', 'check', ['APP_ENV' => 'local']);
    $cache = '$app = require "bootstrap/app.php"; $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap(); file_put_contents("bootstrap/cache/config.php", "<?php return ".var_export(config()->all(), true).";");';
    $process = proc_open([PHP_BINARY, '-r', 'require "vendor/autoload.php"; '.$cache], [], $pipes, $dir, ['APP_ENV' => 'testing', 'DB_DATABASE' => "$dir/one.sqlite"] + getenv());
    if (proc_close($process) !== 0) throw new RuntimeException('The configuration was not cached');
    foreach (['check', 'create'] as $mode) $refused('Use an uncached testing checkout', $mode);
    unlink("$dir/bootstrap/cache/config.php");
    if ($schema(['check'])[0] !== 0) throw new RuntimeException('The configuration without its cache was refused');
    echo "Verified the rows of SQLite as SQL\n";
} finally {
    foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir, FilesystemIterator::SKIP_DOTS), RecursiveIteratorIterator::CHILD_FIRST) as $file) $file->isDir() ? rmdir($file->getPathname()) : unlink($file->getPathname());
    rmdir($dir);
}
