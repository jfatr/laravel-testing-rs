<?php
declare(strict_types=1);

// The rows that each case leaves, written by the factories of PHP and by those of Rust.
//   php rows.php dump APP_ROOT OUT.json      the database that the environment names
//   php rows.php compare PHP_DIR RUST_DIR    column by column, but for random values and times
const TABLES = ['users', 'workspaces', 'projects', 'tasks', 'tags', 'project_tag', 'invoices'];
// What the factories take from Faker, unless a test gives the value: that one is the same on both sides.
const RANDOM = ['users.name', 'users.email', 'workspaces.name', 'projects.name', 'tasks.title', 'tags.name'];

function rows(PDO $pdo, string $key): array
{
    $rows = [];
    foreach (TABLES as $table) {
        // As they were written: two UUIDs of one millisecond may be in any order.
        // MySQL doesn't say how they were written.
        $order = $table === 'project_tag' ? 'project_id, tag_id' : ['sqlite' => 'rowid', 'pgsql' => 'ctid'][$pdo->getAttribute(PDO::ATTR_DRIVER_NAME)] ?? 'id';
        foreach ($pdo->query("select * from $table order by $order")->fetchAll(PDO::FETCH_ASSOC) as $row) {
            foreach ($row as $column => $value) {
                $value = is_bool($value) ? (int) $value : $value;
                $row[$column] = match (true) {
                    $value === null => null,
                    "$table.$column" === 'workspaces.api_token' => 'encrypted:'.(new Illuminate\Encryption\Encrypter($key, 'AES-256-CBC'))->decryptString($value),
                    "$table.$column" === 'users.password' => password_verify('password', $value) ? 'the hash of password, cost '.password_get_info($value)['options']['cost'] : "the hash of another text: $value",
                    default => (string) $value,
                };
            }
            $rows[$table][] = $row;
        }
    }

    return $rows;
}

if ($argv[1] === 'dump') {
    require "$argv[2]/vendor/autoload.php";
    $app = require "$argv[2]/bootstrap/app.php";
    $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
    file_put_contents($argv[3], json_encode(rows(DB::connection()->getPdo(), $app['encrypter']->getKey())));
    exit(0);
}
if ($argv[1] !== 'compare') {
    return;
}

$wrong = [];
$equal = $other = 0;
// A test of Rust has its name in small letters.
$case = static fn (string $file): string => strtolower(basename($file, '.json'));
[$one, $two] = array_map(static fn (string $folder): array => array_column(array_map(static fn ($file) => [$case($file), json_decode(file_get_contents($file), true)], glob("$folder/*.json")), 1, 0), array_slice($argv, 2, 2));
if (! $two || array_diff_key($two, $one)) {
    fwrite(STDERR, "cases without rows of both\n");
    exit(1);
}
$tests = implode('', array_map(file_get_contents(...), glob(dirname(__DIR__).'/app/tests/Browser/*.php')));
$given = static fn (string $text): bool => strlen($text) > 2 && (str_contains($tests, "'$text'") || str_contains($tests, "\"$text\""));
foreach ($two as $name => $rust) {
    $php = $one[$name];
    // Each key as its table and its place: the UUIDs grow with the time, and a sequence with the cases before.
    $keys = static function (array $rows): array {
        $keys = [];
        foreach ($rows as $table => $list) foreach ($list as $index => $row) if (isset($row['id'])) $keys[$table][$row['id']] = "$table #$index";
        return $keys;
    };
    [$a, $b] = [$keys($php), $keys($rust)];
    foreach (TABLES as $table) {
        if (count($php[$table] ?? []) !== count($rust[$table] ?? [])) {
            $wrong[] = "$name: $table has ".count($php[$table] ?? []).' rows by PHP and '.count($rust[$table] ?? []).' by Rust';
            continue;
        }
        foreach ($php[$table] ?? [] as $index => $row) {
            $made = $rust[$table][$index];
            if (array_keys($row) !== array_keys($made)) $wrong[] = "$name: the columns of $table";
            foreach ($row as $column => $value) {
                $got = $made[$column] ?? null;
                $refers = ['id' => $table, 'workspace_id' => 'workspaces', 'owner_id' => 'users', 'project_id' => 'projects', 'tag_id' => 'tags'][$column] ?? null;
                if ($refers !== null) [$value, $got] = [$a[$refers][$value] ?? $value, $b[$refers][$got] ?? $got];
                if ($value === $got) {
                    $equal++;
                    continue;
                }
                $time = static fn ($text): bool => is_string($text) && preg_match('/^\d{4}-\d\d-\d\d \d\d:\d\d:\d\d$/', $text) && abs(strtotime($text) - time()) < 86400;
                $fine = match (true) {
                    $value === null || $got === null => false,
                    in_array("$table.$column", RANDOM, true) => $got !== '' && ! $given($value),
                    // The observer makes it from the name.
                    $column === 'reference' => $got === 'PRJ-'.strtoupper($made['name']) && $value === 'PRJ-'.strtoupper($row['name']),
                    in_array($column, ['created_at', 'updated_at', 'deleted_at', 'email_verified_at'], true) => $time($value) && $time($got),
                    default => false,
                };
                if ($fine) $other++;
                else $wrong[] = "$name: $table.$column of row $index is ".json_encode($value).' by PHP and '.json_encode($got).' by Rust';
            }
        }
    }
}
echo count($two), " cases: $equal values equal, $other random or of the time, ", count($wrong), " different\n", implode("\n", $wrong), $wrong ? "\n" : '';
exit($wrong ? 1 : 0);
