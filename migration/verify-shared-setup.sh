#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
namespace App;
final class Counter {
    public static function next(): int { static $value = 0; return ++$value; }
}
return new \stdClass();
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Counter;
beforeEach(function () {
    $this->first = Counter::next();
    $this->second = Counter::next();
    $this->third = Counter::next();
    $this->fourth = Counter::next();
    $this->fifth = Counter::next();
});
afterEach(function () {
    expect(Counter::next())->toBe(6);
});
test('fresh counter', function () { expect($this->first)->toBe(1); });
test('fifth call', function () { expect($this->fifth)->toBe(5); });
PHP
# Identical fixtures in two files must not create colliding helper names.
cp "$dest/ExampleTest.php" "$dest/OtherTest.php"
php migration/unit-batch.php "$dest/out" "$dest/ExampleTest.php" "$dest/OtherTest.php"
test "$(grep -c '^fn setup_f' "$dest/out/tests.rs")" = 2
test "$(grep -c 'setup_f.*(&mut app, &_checks)' "$dest/out/tests.rs")" = 4
rustc --edition 2021 -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run" --test-threads=2 | grep '4 passed; 0 failed'
UNIT_REPORT_CASES=1 "$dest/out/run" --exact case_f1_0 case_f0_1 --test-threads=2 > "$dest/selected" 2>&1
grep '2 passed; 0 failed' "$dest/selected"
grep '^PASS case_f1_0 ' "$dest/selected"
grep '^PASS case_f0_1 ' "$dest/selected"
for args in '' 'case_f0_0 case_bad' 'case_f0_0 case_f0_0'; do
    if "$dest/out/run" --exact $args > "$dest/invalid" 2>&1; then exit 1; fi
    if grep -q 'test result:' "$dest/invalid"; then exit 1; fi
done
