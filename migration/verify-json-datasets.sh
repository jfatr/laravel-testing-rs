#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/tests" "$dest/context"
echo '{"rows":[{"name":"one","items":[{"n":1}]},{"name":"two","items":[{"n":-2}]}]}' > "$dest/data.json"
cat > "$dest/context/Samples.php" <<'PHP'
<?php
namespace Tests;
final class Samples {
    private const FILE = '/data.json';
    public static function all(): array {
        $path = dirname(__DIR__,1).self::FILE;
        if (!file_exists($path)) throw new \RuntimeException('missing');
        return json_decode(file_get_contents($path),true,512,JSON_THROW_ON_ERROR)['rows'];
    }
    public static function negative(array $row): bool {
        return collect($row['items'])->contains(fn(array $item):bool=>$item['n'] < 0);
    }
}
PHP
cat > "$dest/tests/ExampleTest.php" <<'PHP'
<?php
use Tests\Samples;
function samples(): array {
    $path = dirname(__DIR__,1).'/data.json';
    if (!file_exists($path)) throw new RuntimeException('missing');
    return json_decode((string)file_get_contents($path),true,512,JSON_THROW_ON_ERROR);
}
function selected(callable $keep): array {
    return collect(Samples::all())->filter($keep)
        ->mapWithKeys(fn(array $row):array=>[$row['name']=>[$row]])->all();
}
test('all',function(array $row){
    expect($row['name'])->not->toBeEmpty();
})->with(fn():array=>array_combine(array_column(samples()['rows'],'name'),
    array_map(fn(array $row):array=>[$row],samples()['rows'])));
test('negative',function(array $row){
    expect($row['name'])->toBe('two');
})->with(fn():array=>selected(fn(array $row):bool=>Samples::negative($row)));
test('other',function(array $row){
    expect($row['name'])->toBe('one');
})->with(fn():array=>selected(fn(array $row):bool=>!Samples::negative($row)));
PHP
if php migration/unit.php "$dest/tests/ExampleTest.php" "$dest/unindexed" --sources="$dest/context"; then exit 1; fi
test ! -e "$dest/unindexed/tests.rs"
php migration/unit.php "$dest/tests/ExampleTest.php" "$dest/out" --sources="$dest/context" --sources="$dest/data.json"
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_BOOTSTRAP="$dest/context/Samples.php" "$dest/out/run" | tee "$dest/log"
grep -q '4 passed; 0 failed' "$dest/log"
