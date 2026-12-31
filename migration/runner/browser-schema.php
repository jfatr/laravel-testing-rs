<?php
declare(strict_types=1);

// The tables and the rows of a database of SQLite, MySQL or MariaDB as SQL, for the application in Rust: what
// pg_dump gives of PostgreSQL. From the application's folder, with the environment that names the database.
require getcwd().'/vendor/autoload.php';
$app = require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// The application's own handler may say what failed and end as if nothing had.
set_exception_handler(static function (Throwable $error): never { fwrite(STDERR, $error."\n"); exit(1); });
// Each case has the database of the one before: what it wrote goes back. The first statement that changes a table keeps
// its rows, and says that it was touched.
$track = static function (): void {
    $db = Illuminate\Support\Facades\DB::connection();
    $db->unprepared(<<<'SQL'
        DROP SCHEMA IF EXISTS laravel_test CASCADE;
        CREATE SCHEMA laravel_test;
        CREATE UNLOGGED TABLE laravel_test.touched (relation oid);
        CREATE FUNCTION laravel_test.keep() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$ BEGIN
            IF to_regclass('laravel_test.t'||TG_RELID) IS NULL THEN
                PERFORM pg_advisory_xact_lock(TG_RELID::bigint);
                IF to_regclass('laravel_test.t'||TG_RELID) IS NULL THEN
                    EXECUTE format('CREATE UNLOGGED TABLE laravel_test.%I AS TABLE %I.%I', 't'||TG_RELID, TG_TABLE_SCHEMA, TG_TABLE_NAME);
                END IF;
            END IF;
            INSERT INTO laravel_test.touched VALUES (TG_RELID);
            RETURN NULL;
        END $$;
        CREATE FUNCTION laravel_test.shape() RETURNS text LANGUAGE sql SET search_path = pg_catalog AS $$
            SELECT md5(string_agg(concat_ws(' ', c.oid, c.xmin, c.relfilenode), ',' ORDER BY c.oid)) FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
            WHERE n.nspname <> 'laravel_test' AND n.nspname !~ '^pg_' AND n.nspname <> 'information_schema' AND c.relkind <> 'S' $$;
        -- False when the tables are others: the case needs a new copy.
        CREATE FUNCTION laravel_test.back() RETURNS boolean LANGUAGE plpgsql SET search_path = pg_catalog AS $$ DECLARE one record; names text; BEGIN
            IF laravel_test.shape() <> (SELECT shape FROM laravel_test.known) THEN RETURN false; END IF;
            SET LOCAL session_replication_role = replica;
            FOR one IN SELECT DISTINCT t.relation, n.nspname, c.relname FROM laravel_test.touched t JOIN pg_class c ON c.oid = t.relation JOIN pg_namespace n ON n.oid = c.relnamespace LOOP
                SELECT string_agg(quote_ident(attname), ', ' ORDER BY attnum) INTO names FROM pg_attribute WHERE attrelid = one.relation AND attnum > 0 AND NOT attisdropped AND attgenerated = '';
                EXECUTE format('DELETE FROM %I.%I', one.nspname, one.relname);
                EXECUTE format('INSERT INTO %I.%I (%s) OVERRIDING SYSTEM VALUE SELECT %s FROM laravel_test.%I', one.nspname, one.relname, names, names, 't'||one.relation);
            END LOOP;
            DELETE FROM laravel_test.touched;
            PERFORM setval(format('%I.%I', s.schemaname, s.sequencename)::regclass, coalesce(k.last_value, k.start_value), k.last_value IS NOT NULL)
                FROM pg_sequences s JOIN laravel_test.sequences k USING (schemaname, sequencename) WHERE s.last_value IS DISTINCT FROM k.last_value;
            RETURN true;
        END $$;
        SQL);
    $tables = $db->select("SELECT format('%I.%I', n.nspname, c.relname) AS name FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
        WHERE c.relkind IN ('r', 'p') AND n.nspname !~ '^pg_' AND n.nspname NOT IN ('information_schema', 'laravel_test')");
    // One statement each time: a transaction has a limit of locks.
    foreach (array_chunk($tables, 200) as $some) $db->unprepared(implode("\n", array_map(static fn ($table) =>
        "CREATE TRIGGER laravel_test_keep BEFORE INSERT OR UPDATE OR DELETE OR TRUNCATE ON $table->name FOR EACH STATEMENT EXECUTE FUNCTION laravel_test.keep();", $some)));
    $db->unprepared('CREATE TABLE laravel_test.sequences AS SELECT schemaname, sequencename, start_value, last_value FROM pg_sequences; CREATE TABLE laravel_test.known AS SELECT laravel_test.shape() AS shape;');
};
$mode = $argv[1] ?? '';
if ($mode === 'track') {
    $track();
    exit(0);
}
if ($mode === 'copy') {
    $config = Illuminate\Support\Facades\DB::connection()->getConfig();
    $pdo = new PDO("pgsql:host={$config['host']};port={$config['port']};dbname=postgres", $config['username'], $config['password'], [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
    $name = static fn (string $name): string => '"'.str_replace('"', '""', $name).'"';
    if ($argv[2] === $config['database']) throw new InvalidArgumentException("[browser] database is the one of the copies: {$argv[2]}");
    $pdo->exec("DROP DATABASE IF EXISTS {$name($config['database'])} WITH (FORCE)");
    $pdo->exec("CREATE DATABASE {$name($config['database'])} TEMPLATE {$name($argv[2])}");
    // A sequence behind the rows that a seeder gave a key: the tests of the project pass once some have failed, which
    // moves it. Here each case starts from the same.
    Illuminate\Support\Facades\DB::unprepared(<<<'SQL'
        DO $$ DECLARE one record; last bigint; BEGIN
            FOR one IN SELECT format('%I.%I', n.nspname, c.relname) AS name, a.attname AS key, s.oid::regclass AS sequence, pg_sequence_last_value(s.oid) AS at
                FROM pg_class s JOIN pg_depend d ON d.objid = s.oid AND d.classid = 'pg_class'::regclass AND d.refclassid = 'pg_class'::regclass AND d.deptype IN ('a', 'i')
                JOIN pg_class c ON c.oid = d.refobjid JOIN pg_namespace n ON n.oid = c.relnamespace JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = d.refobjsubid
                WHERE s.relkind = 'S' AND a.atttypid IN ('int2'::regtype, 'int4'::regtype, 'int8'::regtype) LOOP
                EXECUTE format('SELECT max(%I) FROM %s', one.key, one.name) INTO last;
                IF last >= 1 AND last > coalesce(one.at, 0) THEN PERFORM setval(one.sequence, last); END IF;
            END LOOP;
        END $$
        SQL);
    exit(0);
}
if ($mode === 'load') {
    // The tables of a file of SQL, in the place of those that the database has.
    if (Illuminate\Support\Facades\DB::getDriverName() !== 'pgsql') throw new InvalidArgumentException('[rust] schema is of PostgreSQL');
    Illuminate\Support\Facades\DB::unprepared('DROP SCHEMA IF EXISTS laravel_test CASCADE; DROP SCHEMA public CASCADE; CREATE SCHEMA public');
    try {
        Illuminate\Support\Facades\DB::unprepared((string) file_get_contents($argv[2]));
    } catch (Illuminate\Database\QueryException $error) {
        // What PostgreSQL says, and the line. Laravel's own message has the whole file, and what PostgreSQL says after its
        // first line has data: the row of a key that is there twice. A statement that isn't of the tables may have them too.
        $said = preg_replace('/^SQLSTATE\[\w+\]:.*?ERROR:\s*/s', '', $error->getPrevious()->getMessage());
        $first = strtok($said, "\n");
        $sql = (string) file_get_contents($argv[2]);
        $place = '';
        $isOfTables = false;
        // The line of a query within a function is of that query.
        if (!str_contains($said, "\nQUERY:") && preg_match('/^LINE (\d+): (.*)\n( *\^)?/m', $said, $line)) {
            $lines = explode("\n", $sql, (int) $line[1] + 1);
            $from = strlen(implode("\n", array_slice($lines, 0, (int) $line[1] - 1)));
            $of = '';
            // A semicolon in a text, a name, a comment or the body of a function ends no statement.
            $parts = '~\G(?:--[^\n]*+|/\*.*?\*/|(?<![\w])[eE]\'(?:[^\'\\\\]|\\\\.)*+\'|\'[^\']*+\'|"[^"]*+"|(?<![\w$])\$(\w*)\$.*?\$\1\$|[^;])*+;?~s';
            $at = 0;
            while ($at < strlen($sql) && preg_match($parts, $sql, $found, 0, $at) && $found[0] !== '') {
                $of = $found[0];
                $at += strlen($of);
                if ($at > $from + 1) break;
            }
            $of = ltrim((string) preg_replace('~^(?:\s+|--[^\n]*+|/\*.*?\*/)+~s', '', $of));
            $isOfTables = preg_match('/^(CREATE|ALTER|DROP|COMMENT|SET|GRANT|REVOKE)\b/i', $of) === 1;
            $place = $isOfTables && str_contains($lines[(int) $line[1] - 1] ?? '', trim($line[2], '. ')) ? "\n".rtrim($line[0]) : ", at line {$line[1]}";
        }
        if (!$isOfTables) $first = preg_replace('/(: | at or near )".*$/', '', $first);
        fwrite(STDERR, basename($argv[2])." doesn't load: $first$place\n");
        exit(1);
    }
    exit(0);
}
if ($mode === 'create') {
    // The template's database, when the server has none of its name.
    $config = Illuminate\Support\Facades\DB::connection()->getConfig();
    $pgsql = $config['driver'] === 'pgsql';
    $pdo = new PDO(($pgsql ? 'pgsql' : 'mysql').":host={$config['host']};port={$config['port']}".($pgsql ? ';dbname=postgres' : ''), $config['username'], $config['password'], [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
    if (! $pgsql) {
        $pdo->exec('create database if not exists `'.str_replace('`', '``', $config['database']).'`');
    } elseif (! $pdo->query('select 1 from pg_database where datname = '.$pdo->quote($config['database']))->fetchColumn()) {
        $pdo->exec('create database "'.str_replace('"', '""', $config['database']).'"');
    } else {
        // migrate:fresh drops the tables, and a schema dump that writes functions finds them there. Those of an
        // extension are the extension's.
        Illuminate\Support\Facades\DB::unprepared(<<<'SQL'
            DO $$ DECLARE one text; BEGIN
                FOREACH one IN ARRAY ARRAY(SELECT format('%I.%I(%s)', n.nspname, p.proname, pg_get_function_identity_arguments(p.oid)) FROM pg_proc p
                    JOIN pg_namespace n ON n.oid = p.pronamespace WHERE n.nspname = ANY (current_schemas(false))
                    AND NOT EXISTS (SELECT FROM pg_depend d WHERE d.objid = p.oid AND d.classid = 'pg_proc'::regclass AND d.deptype = 'e'))
                LOOP EXECUTE 'DROP ROUTINE IF EXISTS '||one||' CASCADE'; END LOOP;
            END $$
            SQL);
    }
    exit(0);
}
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
