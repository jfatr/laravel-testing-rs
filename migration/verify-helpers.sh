#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/shared.php" <<'PHP'
<?php
use App\Calculator;
throw new RuntimeException('the generator must never execute this file');
function calculate(array $input, int $default = 10): int
{
    $number = $input['number'] ?? $default;
    return Calculator::twice($number);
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
status=0
php migration/unit.php "$dest/unknown.php" "$dest/unknown" "$dest/shared.php" || status=$?
test "$status" = 2
test ! -f "$dest/unknown/tests.rs"
status=0
php migration/unit.php "$dest/cycle.php" "$dest/blocked" "$dest/shared.php" || status=$?
test "$status" = 2
test ! -f "$dest/blocked/tests.rs"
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
