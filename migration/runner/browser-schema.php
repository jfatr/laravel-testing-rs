<?php
declare(strict_types=1);

// The tables and the rows of a database of SQLite, MySQL or MariaDB as SQL, for the application in Rust: what
// pg_dump gives of PostgreSQL. From the application's folder, with the environment that names the database.
require getcwd().'/vendor/autoload.php';
$app = require getcwd().'/bootstrap/app.php';
// The application's own handler may say what failed and end as if nothing had.
$fail = static function (Throwable $error): never { fwrite(STDERR, $error."\n"); exit(1); };
try {
    $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
} catch (Throwable $error) {
    $fail($error);
}
set_exception_handler($fail);
// Every mode but the last one writes on this database, and so does `artisan migrate:fresh`: it has to be the template.
$database = config('database.connections.'.config('database.default'));
if ($app->configurationIsCached()) {
    fwrite(STDERR, "Use an uncached testing checkout\n");
    exit(1);
}
if (! $app->environment('testing') || ($database['database'] ?? null) !== getenv('DB_DATABASE') || ($database['url'] ?? null)) {
    fwrite(STDERR, "Refusing unexpected database configuration\n");
    exit(1);
}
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
        CREATE UNLOGGED TABLE laravel_test.changed (at int);
        -- How many things each catalogue has and the last transaction that wrote one. ALTER SEQUENCE ... RESTART writes the
        -- row of a sequence again as it was, so those go by their values.
        CREATE FUNCTION laravel_test.shape() RETURNS text LANGUAGE sql SET search_path = pg_catalog AS $$
            WITH spaces AS (SELECT oid, xmin FROM pg_namespace WHERE nspname <> 'laravel_test' AND nspname !~ '^pg_' AND nspname <> 'information_schema'),
                 tables AS (SELECT c.oid, c.xmin, c.relkind FROM pg_class c JOIN spaces s ON s.oid = c.relnamespace)
            SELECT concat_ws(' ',
                (SELECT (count(*), max(xmin::text::bigint))::text FROM spaces),
                (SELECT (count(*), max(xmin::text::bigint))::text FROM tables WHERE relkind <> 'S'),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_attribute a JOIN tables t ON t.oid = a.attrelid WHERE t.relkind <> 'S'),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_attrdef a JOIN tables t ON t.oid = a.adrelid),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_constraint a JOIN spaces s ON s.oid = a.connamespace),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_trigger a JOIN tables t ON t.oid = a.tgrelid),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_policy a JOIN tables t ON t.oid = a.polrelid),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_proc a JOIN spaces s ON s.oid = a.pronamespace),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_type a JOIN spaces s ON s.oid = a.typnamespace),
                (SELECT (count(*), max(a.xmin::text::bigint))::text FROM pg_enum a JOIN pg_type t ON t.oid = a.enumtypid JOIN spaces s ON s.oid = t.typnamespace),
                (SELECT (count(*), sum(hashtext(a::text)))::text FROM pg_sequence a JOIN tables t ON t.oid = a.seqrelid)) $$;
        -- Says that a statement changed what is not of this schema, nor of a temporary one.
        CREATE FUNCTION laravel_test.note() RETURNS event_trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path = pg_catalog AS $$ DECLARE own boolean; BEGIN
            IF TG_EVENT = 'sql_drop' THEN
                SELECT bool_and(is_temporary OR schema_name IS NOT DISTINCT FROM 'laravel_test') INTO own FROM pg_event_trigger_dropped_objects();
            ELSE
                SELECT bool_and(schema_name IS NOT NULL AND (schema_name = 'laravel_test' OR schema_name ~ '^pg_temp')) INTO own FROM pg_event_trigger_ddl_commands();
            END IF;
            IF own IS NOT TRUE THEN INSERT INTO laravel_test.changed VALUES (1); END IF;
        END $$;
        -- False when the tables are others: the case needs a new copy.
        CREATE FUNCTION laravel_test.back() RETURNS boolean LANGUAGE plpgsql SET search_path = pg_catalog AS $$ DECLARE one record; names text; BEGIN
            IF EXISTS (SELECT FROM laravel_test.changed) OR NOT (SELECT told FROM laravel_test.known) THEN
                IF laravel_test.shape() <> (SELECT shape FROM laravel_test.known) THEN RETURN false; END IF;
                DELETE FROM laravel_test.changed;
            END IF;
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
    // One statement each time: a transaction has a limit of locks. ALWAYS is also under session_replication_role = replica,
    // and TRUNCATE has nothing else that tells of it.
    foreach (array_chunk($tables, 200) as $some) $db->unprepared(implode("\n", array_map(static fn ($table) =>
        "CREATE TRIGGER laravel_test_keep BEFORE INSERT OR UPDATE OR DELETE OR TRUNCATE ON $table->name FOR EACH STATEMENT EXECUTE FUNCTION laravel_test.keep(); ALTER TABLE $table->name ENABLE ALWAYS TRIGGER laravel_test_keep;", $some)));
    $db->unprepared('CREATE TABLE laravel_test.sequences AS SELECT schemaname, sequencename, start_value, last_value FROM pg_sequences; CREATE TABLE laravel_test.known AS SELECT laravel_test.shape() AS shape, true AS told;');
    try {
        $db->unprepared('CREATE EVENT TRIGGER laravel_test_ddl ON ddl_command_end EXECUTE FUNCTION laravel_test.note(); ALTER EVENT TRIGGER laravel_test_ddl ENABLE ALWAYS;
            CREATE EVENT TRIGGER laravel_test_drop ON sql_drop EXECUTE FUNCTION laravel_test.note(); ALTER EVENT TRIGGER laravel_test_drop ENABLE ALWAYS;');
    } catch (Illuminate\Database\QueryException $error) {
        // A role that is no superuser may not make them: each case asks for the whole shape.
        if ($error->getCode() !== '42501') throw $error;
        $db->unprepared('UPDATE laravel_test.known SET told = false');
    }
};
$mode = $argv[1] ?? '';
if ($mode === 'check') exit(0);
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
        // migrate:fresh leaves the views and the routines of the migrations before.
        $own = '`'.str_replace('`', '``', $config['database']).'`';
        $pdo->exec("drop database if exists $own");
        $pdo->exec("create database $own");
    } elseif (! $pdo->query('select 1 from pg_database where datname = '.$pdo->quote($config['database']))->fetchColumn()) {
        $pdo->exec('create database "'.str_replace('"', '""', $config['database']).'"');
    } else {
        // pg_dump writes the event triggers of $track, whatever schemas it is told to leave out.
        Illuminate\Support\Facades\DB::unprepared('DROP SCHEMA IF EXISTS laravel_test CASCADE');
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
// Only the columns that can be written: a generated one is made again from the others.
$columns = static fn (string $table): array => $driver === 'sqlite'
    ? array_column(array_filter($pdo->query("pragma table_xinfo({$name($table)})")->fetchAll(PDO::FETCH_ASSOC), static fn (array $column): bool => (int) $column['hidden'] === 0), 'name')
    : $pdo->query("select column_name from information_schema.columns where table_schema = database() and table_name = {$pdo->quote($table)} and extra not like '%VIRTUAL GENERATED%' and extra not like '%STORED GENERATED%' order by ordinal_position")->fetchAll(PDO::FETCH_COLUMN);
// As SQLite writes each value, with its type and all its digits. quote() ends a text at its first null byte.
$written = static fn (string $column): string => "case when typeof($column) = 'text' and instr($column, char(0)) then 'CAST(X''' || hex($column) || ''' AS TEXT)' else quote($column) end";
$literal = static fn (mixed $value): string => match (true) {
    $value === null => 'NULL',
    is_int($value), is_float($value) => var_export($value, true),
    !mb_check_encoding((string) $value, 'UTF-8'), str_contains((string) $value, "\0") => "X'".bin2hex((string) $value)."'",
    default => $pdo->quote((string) $value),
};
foreach ($tables as [$table]) {
    if (!$own = array_map($name, $columns($table))) continue;
    $rows = $pdo->query('select '.implode(', ', $driver === 'sqlite' ? array_map($written, $own) : $own).' from '.$name($table), PDO::FETCH_NUM);
    foreach ($rows as $row) echo 'INSERT INTO ', $name($table), ' (', implode(', ', $own), ') VALUES (', implode(', ', $driver === 'sqlite' ? $row : array_map($literal, $row)), ");\n";
}
// Where an AUTOINCREMENT goes on, past the rows that were deleted.
if ($driver === 'sqlite' && $pdo->query("select 1 from sqlite_master where name = 'sqlite_sequence'")->fetchColumn()) {
    foreach ($tables as [$table]) {
        $last = $pdo->query("select quote(seq) from sqlite_sequence where name = {$pdo->quote($table)}")->fetchColumn();
        if ($last !== false) echo "DELETE FROM sqlite_sequence WHERE name = {$pdo->quote($table)};\nINSERT INTO sqlite_sequence (name, seq) VALUES ({$pdo->quote($table)}, $last);\n";
    }
}
if ($driver === 'sqlite') foreach ($pdo->query("select sql from sqlite_master where type in ('index','trigger','view') and sql is not null order by rowid")->fetchAll(PDO::FETCH_COLUMN) as $sql) echo $sql, ";\n";
if ($driver === 'sqlite') exit(0);
echo "SET FOREIGN_KEY_CHECKS=1;\n";
// The routines, the views and the triggers, which come after the rows: a trigger would change them. Each one is made in
// another database first, and has to be the same there.
$database = $pdo->query('select database()')->fetchColumn();
$refuse = static function (string $what, string $why): never {
    fwrite(STDERR, "The databases of the browser tests can't have the $what of the application: $why\n");
    exit(1);
};
$other = $pdo->query("select table_type, table_name from information_schema.tables where table_schema = database() and table_type not in ('BASE TABLE', 'VIEW')")->fetch(PDO::FETCH_NUM);
if ($other) $refuse(strtolower($other[0])." $other[1]", 'only tables, views, routines and triggers are copied');
// By "kind name": its SHOW CREATE, and the settings that it keeps.
$objects = static function () use ($pdo, $name, $refuse): array {
    $found = [];
    foreach ($pdo->query("select kind, name from (select routine_type as kind, routine_name as name, 0 as at, 0 as turn from information_schema.routines where routine_schema = database()
        union all select 'VIEW', table_name, 1, 0 from information_schema.views where table_schema = database()
        union all select 'TRIGGER', trigger_name, 2, action_order from information_schema.triggers where trigger_schema = database()) objects order by at, turn, name")->fetchAll(PDO::FETCH_NUM) as [$kind, $object]) {
        $row = $pdo->query("show create $kind {$name($object)}")->fetch(PDO::FETCH_NUM);
        // A view has no mode: MySQL writes it again in its own words.
        if ($kind === 'VIEW') array_splice($row, 1, 0, '');
        [, $mode, $sql, $client, $collation] = $row;
        if ($sql === null) $refuse(strtolower($kind)." $object", 'the user of the database may not read it');
        $found["$kind {$name($object)}"] = ["SET sql_mode = {$pdo->quote($mode)}, character_set_client = $client, collation_connection = $collation", $sql];
    }
    return $found;
};
if (!$known = $objects()) exit(0);
$label = static fn (string $key): string => strtolower(strstr($key, ' ', true)).' '.str_replace('``', '`', substr(strstr($key, ' '), 2, -1));
foreach ($known as $key => [, $sql]) if (stripos($sql, $database) !== false) $refuse($label($key), "it names its database, $database");
$tables = $pdo->query("select table_name from information_schema.tables where table_schema = database() and table_type = 'BASE TABLE'")->fetchAll(PDO::FETCH_COLUMN);
[$own, $trial] = [$name($database), $name($database.'_0')];
$session = 'SET @laravel_test_mode = @@sql_mode, @laravel_test_client = @@character_set_client, @laravel_test_collation = @@collation_connection';
$back = 'SET sql_mode = @laravel_test_mode, character_set_client = @laravel_test_client, collation_connection = @laravel_test_collation';
$ordered = [];
$pdo->exec("drop database if exists $trial");
$pdo->exec("create database $trial");
try {
    $pdo->exec("use $trial");
    foreach ($tables as $table) $pdo->exec("create table {$name($table)} like $own.{$name($table)}");
    $pdo->exec($session);
    // A view may be of another one that comes later by its name.
    for ($left = $known; $left; ) {
        $errors = [];
        foreach ($left as $key => [$settings, $sql]) {
            try {
                $pdo->exec($settings);
                $pdo->exec($sql);
                $ordered[$key] = $known[$key];
                unset($left[$key]);
            } catch (PDOException $error) {
                $errors[$key] = $error->getMessage();
            }
        }
        if (count($errors) > 0 && array_keys($errors) === ($failed ?? null)) break;
        $failed = array_keys($errors);
    }
    $pdo->exec($back);
    $copied = $left ? [] : $objects();
} finally {
    $pdo->exec("drop database $trial");
}
foreach ($left as $key => $_) $refuse($label($key), $errors[$key]);
foreach ($known as $key => $object) if (($copied[$key] ?? null) !== $object) $refuse($label($key), 'its copy is another: '.($copied[$key][1] ?? 'there is none'));
$isTrigger = static fn (string $key): bool => str_starts_with($key, 'TRIGGER ');
foreach (['objects' => array_filter($ordered, static fn ($key) => !$isTrigger($key), ARRAY_FILTER_USE_KEY), 'triggers' => array_filter($ordered, $isTrigger, ARRAY_FILTER_USE_KEY)] as $part => $some) {
    if (!$some) continue;
    echo "-- laravel_test $part\n$session;\n";
    foreach ($some as $key => [$settings, $sql]) echo 'DROP ', preg_replace('/ /', ' IF EXISTS ', $key, 1), ";\n$settings;\n$sql;\n";
    echo "$back;\n";
}
