#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/shared.php" <<'PHP'
<?php
use App\Calculator;
throw new RuntimeException('the generator must never execute this file');
const SHARED_BYTES = "A\nB";
const SHARED_INPUT = ['value'=>42];
function addPair(int $a, int $b): int { return $a + $b; }
function gathered(mixed ...$given): array { return $given; }
function calculate(array $input, int $default = 10): int
{
    $number = $input['number'] ?? $default;
    return Calculator::twice($number);
}
function leafTypes(mixed $value): mixed {
    if (!is_array($value)) { return get_debug_type($value); }
    return array_map(leafTypes(...),$value);
}
function findFirstPositiveItem(array $values): int {
    $count = 0;
    foreach ($values as $item) {
        if ($item === 0) { $count++; }
        elseif ($item > 0) { return $item; }
    }
    return -$count;
}
function recursiveHelper() { return recursiveHelper(); }
PHP
cat > "$dest/case.php" <<'PHP'
<?php
declare(strict_types=1);
use App\Calculator;
test('catch and rethrow boundaries', function () {
    try {
        Calculator::reject();
    } catch (InvalidArgumentException $exception) {
        expect(false)->toBeTrue();
    } catch (DomainException|RuntimeException $exception) {
        expect($exception->getMessage())->toContain('value');
    } finally {
        expect(Calculator::twice(1))->toBe(2);
    }
    $n = 2;
    expect(function () use ($n) {
        Calculator::twice($n);
        Calculator::reject();
    })->toThrow(DomainException::class);
});
test('uses defaults', function () {
    expect(findFirstPositiveItem([0,5,7],9))->toBe(5);
    $mode = 'picked';
    match ($mode) {
        'skipped'=>expect(false)->toBeTrue(),
        'picked'=>expect(4)->toBe(4),
    };
    expect(leafTypes(['a'=>[5,'x']]))->toBe(['a'=>['int','string']]);
    expect(SHARED_BYTES)->toBe("A\nB");
    $pairs = ['sample'=>[5,7]];
    expect(addPair(...$pairs['sample']))->toBe(12);
    [$first,$second,$named] = [[1,2],[3],['number'=>4]];
    expect(gathered(...$first, ...$second))->toBe([1,2,3]);
    expect(gathered(...$second, ...$named))->toBe([3,'number'=>4]);
    expect(fn()=>gathered(...$named, ...$named))->toThrow(Error::class,'overwrites previous argument');
    expect(SHARED_INPUT['value'])->toBe(42);
    $mapped = array_map(fn(int $value): int => $value + 1, ['left'=>1,'right'=>2]);
    expect($mapped)->toBe(['left'=>2,'right'=>3]);
    expect(calculate(default: 7, input: []))->toBe(14);
    expect(calculate([]))->toBe(20)->and(calculate(['number'=>'5']))->toBe(10);
    expect(fn()=>Calculator::reject())->toThrow(DomainException::class,'invalid');
});
PHP
cat > "$dest/bootstrap.php" <<'PHP'
<?php
namespace App;
class Calculator {
    public static function twice(int $n): int { return $n*2; }
    public static function reject(): void { throw new \DomainException('invalid value'); }
}
PHP
export UNIT_BOOTSTRAP="$dest/bootstrap.php"
php migration/unit.php "$dest/case.php" "$dest/out" "$dest/shared.php"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
sed 's/invalid value/unexpected/' "$dest/bootstrap.php" > "$dest/mutant.php"
if UNIT_BOOTSTRAP="$dest/mutant.php" "$dest/out/run" > "$dest/log"; then exit 1; fi
grep -q 'wrong exception message' "$dest/log"
echo '<?php test("cycle",function(){ expect(recursiveHelper())->toBeNull(); });' > "$dest/cycle.php"
echo '<?php test("bad name",function(){ expect(calculate(input: [], missing: 1))->toBe(20); });' > "$dest/unknown.php"
# PHP finds out when it calls: the case is written and fails with its error, as in Pest.
php migration/unit.php "$dest/unknown.php" "$dest/unknown" "$dest/shared.php"
rustc --edition 2021 --test -D warnings "$dest/unknown/tests.rs" -o "$dest/unknown/run"
if "$dest/unknown/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'ServiceException at PHP binding 0 (Error)' "$dest/log"
grep -q '0 passed; 1 failed' "$dest/log"
# A function that calls itself without end is of PHP, whose memory limit stops it. The case says so.
php migration/unit.php "$dest/cycle.php" "$dest/blocked" "$dest/shared.php"
rustc --edition 2021 --test -D warnings "$dest/blocked/tests.rs" -o "$dest/blocked/run"
mkdir "$dest/ini"
echo 'memory_limit = 64M' > "$dest/ini/limit.ini"
if PHP_INI_SCAN_DIR=":$dest/ini" "$dest/blocked/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'Allowed memory size of 67108864 bytes exhausted' "$dest/log"
grep -q 'the PHP process of this case stopped' "$dest/log"
grep -q '0 passed; 1 failed' "$dest/log"
cat > "$dest/nested.php" <<'PHP'
<?php
function verifiedValue($inner) {
    expect($inner)->toBe($inner);
    return 3;
}
test('outer subject survives an inner expectation',function () {
    expect(3)->toBe(verifiedValue(7));
});
test('inner subject cannot make an outer mismatch pass',function () {
    expect(7)->toBe(verifiedValue(3));
});
PHP
php migration/unit.php "$dest/nested.php" "$dest/nested"
rustc --edition 2021 --test -D warnings "$dest/nested/tests.rs" -o "$dest/nested/run"
if "$dest/nested/run" > "$dest/nested.log" 2>&1; then exit 1; fi
grep -q 'case_0 ... ok' "$dest/nested.log"
grep -q 'case_1 ... FAILED' "$dest/nested.log"
cat > "$dest/guards.php" <<'PHP'
<?php
function firstPositive(array $values): int {
    foreach ($values as $value) {
        if ($value > 0) { return $value; }
    }
    return -1;
    // End of search.
}
function adjusted(array $values): int {
    if (count($values) > 0) {
        $n = firstPositive($values);
        if ($n > 0) { return $n + 1; }
    }
    return 0;
}
test('return exits only its helper',function () {
    expect(2.5 + 3 - 1.25)->toBe(4.25);
    expect(2 - 0.5)->toBe(1.5);
    expect(adjusted([-2,5,8]))->toBe(6);
    expect(adjusted([-2]))->toBe(0);
    expect(adjusted([]))->toBe(0);
    $read = function (array $values): int {
        foreach ($values as $n) {
            if ($n > 0) { return adjusted([$n]); }
        }
        return -1;
    };
    expect($read([2,4]))->toBe(3);
    expect($read([]))->toBe(-1);
    // A trailing comment is not an executable statement.
});
PHP
php migration/unit.php "$dest/guards.php" "$dest/guards"
rustc --edition 2021 --test -D warnings "$dest/guards/tests.rs" -o "$dest/guards/run"
UNIT_REPORT_CHECKS=1 "$dest/guards/run" --nocapture 2> "$dest/guards.log"
grep -q 'case_0: 7 checks' "$dest/guards.log"
cat > "$dest/boundary.php" <<'PHP'
<?php
function crossesFinally(bool $flag): int {
    try {
        if ($flag) { return 1; }
    } finally {
        expect(true)->toBeTrue();
    }
    return 0;
}
test('return across cleanup requires review',function () {
    expect(crossesFinally(true))->toBe(1);
});
test('a return in the test cannot bypass assertions',function () {
    if (true) { return; }
    expect(true)->toBeFalse();
});
PHP
status=0
php migration/unit.php "$dest/boundary.php" "$dest/boundary" || status=$?
test "$status" = 2
test ! -f "$dest/boundary/tests.rs"
cat > "$dest/cleanup.php" <<'PHP'
<?php
function finishedValue(object $state): int {
    try {
        $state->value = 4;
        return $state->value;
    } finally { $state->value = 7; }
}
test('cleanup after a helper return',function(){
    $state = new stdClass();
    expect(finishedValue($state))->toBe(4);
    expect($state->value)->toBe(7);
});
test('cleanup after a callback returns or throws',function(){
    $state = new stdClass();
    $run = function(bool $fail) use ($state): int {
        try {
            $state->value = 8;
            if ($fail) { throw new RuntimeException('failed'); }
            return $state->value;
        } finally { $state->value = 9; }
    };
    expect($run(false))->toBe(8);
    expect($state->value)->toBe(9);
    $state->value = 0;
    expect(fn()=>$run(true))->toThrow(RuntimeException::class);
    expect($state->value)->toBe(9);
});
PHP
php migration/unit.php "$dest/cleanup.php" "$dest/cleanup" || { cat "$dest/cleanup/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/cleanup/tests.rs" -o "$dest/cleanup/run"
"$dest/cleanup/run"
cat > "$dest/setting.php" <<'PHP'
<?php
function settingNumber(string $line): ?int {
    if (preg_match('/^key=(?<number>[0-9]+)$/',$line,$found)!==1) {
        return null;
    }
    return (int)$found['number'];
}
test('captures survive a guard',function(){
    expect(settingNumber('key=21'))->toBe(21);
    expect(settingNumber('missing'))->toBeNull();
});
PHP
php migration/unit.php "$dest/setting.php" "$dest/setting"
rustc --edition 2021 --test -Dwarnings "$dest/setting/tests.rs" -o "$dest/setting/run"
"$dest/setting/run"
mkdir "$dest/migrations"
echo '<?php return ["version"=>4];' > "$dest/migrations/2020_01_01_000000_example.php"
cat > "$dest/context.php" <<'PHP'
<?php
function app() { return new class {
    public function environment(string $name): bool { return $name===getenv('SAMPLE_ENV'); }
}; }
// The environment the application booted in. A test may still change app()['env'].
function config(string $key): mixed { return $key==='app.env' ? getenv('SAMPLE_ENV') : null; }
function database_path(string $file): string { return __DIR__.'/'.$file; }
return new stdClass;
PHP
cat > "$dest/fixture.php" <<'PHP'
<?php
test('dated migration fixture',function(){
    $migration = require database_path('migrations/2020_01_01_000000_example.php');
    expect($migration['version'])->toBe(4);
});
function migrationVersion(string $file): int {
    $migration = require database_path('migrations/'.$file);
    return $migration['version'];
}
test('dated migration that a helper names',function(){
    expect(migrationVersion('2020_01_01_000000_example.php'))->toBe(4);
});
PHP
# A path out of the folder of migrations stops the case, and no test can expect that.
cat > "$dest/outside.php" <<'PHP'
<?php
function load(string $file): mixed { return require database_path('migrations/'.$file); }
test('outside',function(){ expect(fn()=>load('../context.php'))->toThrow(LogicException::class); });
PHP
php migration/unit.php "$dest/fixture.php" "$dest/fixture"
rustc --edition 2021 --test -Dwarnings "$dest/fixture/tests.rs" -o "$dest/fixture/run"
export UNIT_BOOTSTRAP="$dest/context.php"
SAMPLE_ENV=testing "$dest/fixture/run"
if SAMPLE_ENV=local "$dest/fixture/run" > "$dest/blocked.log" 2>&1; then exit 1; fi
grep -q '2 failed' "$dest/blocked.log"
php migration/unit.php "$dest/outside.php" "$dest/outside"
rustc --edition 2021 --test -Dwarnings "$dest/outside/tests.rs" -o "$dest/outside/run"
if SAMPLE_ENV=testing "$dest/outside/run" > "$dest/outside.log" 2>&1; then exit 1; fi
grep -q 'Invalid migration path' "$dest/outside.log"
# A path outside of the migrations is refused, and a test that expects an exception does not take the refusal for it.
sed "s/expect(migrationVersion('2020_01_01_000000_example.php'))->toBe(4)/expect(fn()=>migrationVersion('..\/context.php'))->toThrow(LogicException::class,'Invalid migration path')/" "$dest/fixture.php" > "$dest/expected.php"
php migration/unit.php "$dest/expected.php" "$dest/expected"
rustc --edition 2021 --test -Dwarnings "$dest/expected/tests.rs" -o "$dest/expected/run"
if SAMPLE_ENV=testing "$dest/expected/run" > "$dest/expected.log" 2>&1; then exit 1; fi
grep -q 'case_0 ... ok' "$dest/expected.log"
grep -q 'LogicException: Invalid migration path' "$dest/expected.log"
grep -q '1 passed; 1 failed' "$dest/expected.log"
