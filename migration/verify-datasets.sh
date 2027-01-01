#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
dataset('sizes', ['zero'=>[0],'a'=>-1,'ok'=>true,'items'=>[[1,2]]]);
test('rows', function ($n) { expect($n)->toBe($n); })->with('sizes');
test('plain', function ($n) { expect($n)->toBe($n); })->with([1,'yes',true,null,[[-1]],1]);
test('typed', function (array $ns, bool $flag, int $n, string $metadata) {
    expect($ns[0])->toBe($n)->and($flag)->toBeTrue();
})->with(['sample'=>[[-1],true,-1,'ignored']]);
test('dots', function ($s) { expect($s)->toBe('1234567890123456789012345678.abcdefghijklmno'); })
    ->with(['1234567890123456789012345678.abcdefghijklmno']);
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r["standalone"]!==4 || count($r["cases"])!==12 ||
    !str_contains($r["cases"][11]["name"],"5678….jklmno") ||
    !str_ends_with($r["cases"][4]["name"],"(1) #1\"") ||
    !str_ends_with($r["cases"][9]["name"],"(1) #2\"")) exit(1);
' "$dest/out/report.json"
cat > "$dest/BlockedTest.php" <<'PHP'
<?php
dataset('later', fn()=>range(1,1025));
test('lazy',function($n){expect($n)->toBe(1);})->with('later');
test('invalid row',function(int $n){expect($n)->toBe(1);})->with([1,'x']);
PHP
status=0
php migration/unit.php "$dest/BlockedTest.php" "$dest/blocked" || status=$?
test "$status" = 2
test ! -f "$dest/blocked/tests.rs"

cat > "$dest/Providers.php" <<'PHP'
<?php
function impureRows(): array {
    file_put_contents(getenv('DATASET_MARKER'),'executed');
    return ['row'=>[1]];
}
function recursiveRows(): array { return recursiveRows(); }
function argumentRows(int $n): array { return ['row'=>[$n]]; }
function dynamicRows(): array { return ['row'=>[random_int(1,unknownLimit())]]; }
function duplicateRows(): array { return ['row'=>[1],'row'=>[2]]; }
test('impure',function(int $n){ expect($n)->toBe(1); })->with(impureRows());
test('recursive',function(int $n){ expect($n)->toBe(1); })->with(fn(): array => recursiveRows());
test('argument',function(int $n){ expect($n)->toBe(1); })->with(argumentRows(1));
test('dynamic',function(int $n){ expect($n)->toBe(1); })->with(dynamicRows());
test('duplicate',function(int $n){ expect($n)->toBe(1); })->with(duplicateRows());
test('wrong type',function(int $n){ expect($n)->toBe(1); })->with(fn(): string => [1]);
PHP
export DATASET_MARKER="$dest/marker"
status=0
php migration/unit.php "$dest/Providers.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r["declared"]!==6 || count($r["review"])!==6 || $r["cases"]) exit(1);
' "$dest/review/report.json"
echo "dataset('unused',impureRows());" >> "$dest/Providers.php"
status=0
php migration/unit.php "$dest/Providers.php" "$dest/unused" || status=$?
test "$status" = 2
grep -q 'dynamic dataset registration' "$dest/unused/report.json"
test ! -e "$DATASET_MARKER"

# Check partial suites without running them or silently accepting omissions.
mkdir "$dest/scope"
cat > "$dest/shared.php" <<'PHP'
<?php
const SAMPLE_ROWS = ['number'=>42];
throw new RuntimeException('must not include helper files');
PHP
cat > "$dest/scope/PartialTest.php" <<'PHP'
<?php
test('shared literal',function () { expect(SAMPLE_ROWS['number'])->toBe(0); });
test('unresolved',function () { expect(missingFunction())->toBeTrue(); });
PHP
status=0
php migration/unit-check.php "$dest/check" --helper="$dest/shared.php" "$dest/scope" || status=$?
test "$status" = 2
test ! -e "$dest/check/0/run"
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r!==["files"=>1,"incomplete_files"=>1,"declared"=>2,"translated"=>1,"compiled_cases"=>1]) exit(1);
' "$dest/check/summary.json"
if php migration/unit-batch.php "$dest/partial" --helper="$dest/shared.php" "$dest/scope/PartialTest.php" > "$dest/rejected.log" 2>&1; then exit 1; fi
grep -q "Incomplete suite" "$dest/rejected.log"
cp "$dest/ExampleTest.php" "$dest/scope/PartialTest.php"
php migration/unit-check.php "$dest/complete" "$dest/scope"
grep -q '"compiled_cases":12' "$dest/complete/summary.json"

cat > "$dest/LoopTest.php" <<'PHP'
<?php
describe('rows',function(){
    foreach (['short'=>'a','long'=>'abc'] as $name=>$value) {
        test("length of {$name}",function() use ($name,$value) {
            expect(strlen($value))->toBe($name === 'short' ? 1 : 3);
        });
    }
});
PHP
php migration/unit.php "$dest/LoopTest.php" "$dest/loop"
rustc --edition 2021 --test -D warnings "$dest/loop/tests.rs" -o "$dest/loop/run"
printf '%s\n' '<?php return null;' > "$dest/boot.php"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/loop/run"
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r["declared"]!==1 || count($r["cases"])!==2 ||
    !str_ends_with($r["cases"][0]["name"],"length of short") ||
    !str_ends_with($r["cases"][1]["name"],"length of long")) exit(1);
' "$dest/loop/report.json"
sed "s/'long'=>'abc'/'long'=>makeValue()/" "$dest/LoopTest.php" > "$dest/InvalidLoop.php"
status=0
php migration/unit.php "$dest/InvalidLoop.php" "$dest/invalid-loop" || status=$?
test "$status" = 2
test ! -f "$dest/invalid-loop/tests.rs"
cat > "$dest/Guarded.php" <<'PHP'
<?php
const SAMPLE_PREFIX = 'item';
if (!function_exists('makeLabel')) {
    function makeLabel(string $prefix): string { return $prefix.'-42'; }
}
test('constant argument',function(string $label) {
    expect($label)->toBe('item-42');
})->with(['sample'=>[makeLabel(SAMPLE_PREFIX)]]);
PHP
php migration/unit.php "$dest/Guarded.php" "$dest/guarded"
rustc --edition 2021 --test -D warnings "$dest/guarded/tests.rs" -o "$dest/guarded/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/guarded/run"
sed "s/function_exists('makeLabel')/function_exists('different')/" "$dest/Guarded.php" > "$dest/Mismatch.php"
status=0
php migration/unit.php "$dest/Mismatch.php" "$dest/mismatch" || status=$?
test "$status" = 2
test ! -f "$dest/mismatch/tests.rs"
cat > "$dest/Labels.php" <<'PHP'
<?php
const SAMPLE_PATH = '/v1/sample';
test('escaped',function(string $input) { expect($input)->not->toBeEmpty(); })->with([SAMPLE_PATH,"line\n  next"]);
test('floating',function(float $n) { expect($n)->toBeLessThan(1); })->with([[0.0],[-50.0]]);
function rowCallbacks(): array {
    $make = function(int $n): int { return $n+1; };
    return ['row'=>[['make'=>$make]]];
}
test('nested callback',function(array $entry) { expect($entry['make'](2))->toBe(3); })->with(rowCallbacks());
PHP
php migration/unit.php "$dest/Labels.php" "$dest/labels" || { cat "$dest/labels/report.json"; exit 1; }
php -r '
$cases=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR)["cases"];
if (count($cases)!==5) exit(1);
foreach (["/v1/sample","linenext","(0.0)","(-50.0)"] as $i=>$fragment)
    if (!str_contains($cases[$i]["name"],$fragment)) exit(1);
' "$dest/labels/report.json"
rustc --edition 2021 --test -Dwarnings "$dest/labels/tests.rs" -o "$dest/labels/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/labels/run"

mkdir -p "$dest/tests/Arch" "$dest/database/schema"
printf 'sample' > "$dest/database/schema/test-schema.sql"
cat > "$dest/tests/Arch/FixtureTest.php" <<'PHP'
<?php
function boundedRows(): array { return ['row'=>[random_int(1,2)]]; }
test('bounded random input',function(int $n){
    expect($n)->toBeGreaterThan(0)->toBeLessThan(3);
})->with(boundedRows());
function pieces(int $n): string {
    $left = $n - 1;
    $parts = [];
    while ($left>0) {
        $size = min(3,$left);
        $parts[] = str_repeat('a',$size);
        $left -= $size + 1;
    }
    return implode('.',$parts);
}
test('local named fixtures',function(string $schema,string $value){
    expect($schema)->toBe('sample');
    expect($value)->toBe('aaa.aa');
})->with(['sample'=>[file_get_contents(dirname(__DIR__,2).'/database/schema/test-schema.sql'),pieces(7)]]);
PHP
php migration/unit.php "$dest/tests/Arch/FixtureTest.php" "$dest/fixtures"
rustc --edition 2021 --test -Dwarnings "$dest/fixtures/tests.rs" -o "$dest/fixtures/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/fixtures/run"

cat > "$dest/products.php" <<'PHP'
<?php
dataset('values', ['one'=>[1],'two'=>[2]]);
dataset('words', ['cat'=>['cat'],'dog'=>['dog']]);
test('cartesian',function(int $value,string $word) {
    expect($value)->toBeGreaterThan(0);
    expect(strlen($word))->toBe(3);
})->with('values','words');
PHP
php migration/unit.php "$dest/products.php" "$dest/products"
rustc --edition 2021 --test -Dwarnings "$dest/products/tests.rs" -o "$dest/products/run"
UNIT_BOOTSTRAP="$dest/boot.php" "$dest/products/run" > "$dest/products/result"
grep -q '4 passed; 0 failed' "$dest/products/result"

# unit-build.php: what the translator asks for and isn't there is in the key of the batch.
mkdir -p "$dest/keyed/tests/Feature"
cat > "$dest/keyed/tests/Feature/AmountTest.php" <<'PHP'
<?php
test('amount',function(int $n) { expect($n)->toBeGreaterThan(0); })->with('amounts');
test('seed',function(int $n) { expect($n)->toBeGreaterThan(0); })->with(range(1,max(1,(int)env('SPEC_SEEDS',1))));
PHP
amounts() { printf "<?php\ndataset('amounts',[%s]);\n" "$1" > "$dest/keyed/tests/$2"; }
keyed() {
    built=$(php migration/unit-build.php "$dest/keyed/cache" "$dest/keyed/tests/Feature/AmountTest.php")
    cases=$("$built" | sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p')
    test "$cases" = "$1"
}
amounts '1' Datasets.php
keyed 2; first=$built
amounts '1,2' Datasets.php
keyed 3; test "$built" != "$first"
amounts '1,2,3' Feature/Datasets.php
keyed 4; nearer=$built
mkdir "$dest/keyed/tests/Feature/Datasets"
rm "$dest/keyed/tests/Feature/Datasets.php"
amounts '1,2,3,4' Feature/Datasets/more.php
keyed 5; test "$built" != "$nearer"
rm -r "$dest/keyed/tests/Feature/Datasets"
amounts '1' Datasets.php
export SPEC_SEEDS=2
keyed 3; test "$built" != "$first"
unset SPEC_SEEDS
keyed 2; test "$built" = "$first"
