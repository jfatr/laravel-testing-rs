#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d "$PWD/baseline/UnitParityXXXXXX")
trap 'rm -rf -- "$dest"' EXIT
suite=$(basename "$dest")
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
dataset('quantities', ['one'=>[1],'two'=>[2]]);
test('combines rows',function (int $quantity,string $colour) {
    expect($quantity)->toBeGreaterThan(0);
    expect($colour)->toBeString();
})->with('quantities')->with(['red','blue']);
test('bound value',function (int $value) {
    expect($value)->toBe(5);
})->with(['sum'=>[fn(): int => 2+3]]);
test('closure stays callable',function (Closure $read) {
    expect($read())->toBe('item');
})->with(['read'=>[fn(): string => 'item']]);
test('checks every item',function () {
    expect(['a'=>1,'b'=>2])->each->toBeInt();
    expect([1,2,3])->each->not->toBe(0);
});
test('retains the asserted instance',function () {
    $source = new stdClass();
    $item = expect($source)->toBeInstanceOf(stdClass::class)->value;
    expect($item)->toBe($source);
});
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out" || { cat "$dest/out/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
export UNIT_BOOTSTRAP="$PWD/baseline/vendor/autoload.php" UNIT_REPORT_CHECKS=1
"$dest/out/run" --test-threads=1 --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
(
    cd baseline
    php vendor/bin/pest --test-directory="$suite" "$suite/ExampleTest.php" --colors=never --no-coverage --log-junit "$dest/original.xml"
)
cat > "$dest/compare.php" <<'PHP'
<?php
$dir = $argv[1];
$report = json_decode(file_get_contents("$dir/out/report.json"),true,flags:JSON_THROW_ON_ERROR);
preg_match_all('/(case_[0-9_]+): ([0-9]+) checks/',file_get_contents("$dir/checks"),$matches);
$counts = array_combine($matches[1],$matches[2]);
$actual = $original = [];
foreach ($report['cases'] as $case) $actual[] = [$case['name'],(int)$counts[$case['rust']]];
foreach (simplexml_load_file("$dir/original.xml")->xpath('//testcase') as $case) {
    if ($case->children()->count()) throw new RuntimeException('Unexpected non-passing case');
    $original[] = [(string)$case['name'],(int)$case['assertions']];
}
if (count($actual)!==8 || $original!==$actual) {
    echo json_encode(compact('original','actual'),JSON_PRETTY_PRINT),"\n";
    exit(1);
}
echo "Verified 8 Pest and Rust cases with matching names and assertion counts\n";
PHP
php "$dest/compare.php" "$dest"
cat > "$dest/Negative.php" <<'PHP'
<?php
test('later item fails',function () { expect([1,2,3])->each->not->toBe(3); });
test('wrong type',function () {
    $item = expect(new stdClass())->toBeInstanceOf(DateTime::class)->value;
    expect($item)->not->toBeNull();
});
PHP
php migration/unit.php "$dest/Negative.php" "$dest/negative"
rustc --edition 2021 --test -D warnings "$dest/negative/tests.rs" -o "$dest/negative/bad"
if "$dest/negative/bad" >"$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors"
