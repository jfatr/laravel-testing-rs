#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
todo('pending implementation');
test('unconditional',function(){ expect(false)->toBeTrue(); })->skip('retired');
describe('disabled',function(){
    test('nested',function(){ expect(false)->toBeTrue(); });
})->skip('closed');
describe('conditional group',function(){
    test('child',function(){ expect(false)->toBeTrue(); });
})->skip(fn (): bool => true,'not installed');
test('conditional',function(){ expect(false)->toBeTrue(); })->skip(fn():bool => true,'not available');
test('runs',function(){ expect(true)->toBeTrue(); })->skip(fn():bool => false);
test('dynamic',function(){
    if (true) { test()->markTestSkipped('not configured'); }
    expect(false)->toBeTrue();
});
PHP
php migration/unit-batch.php "$dest/out" --preserve-inactive "$dest/ExampleTest.php"
rustc --edition 2021 -Dwarnings "$dest/out/tests.rs" -o "$dest/batch"
"$dest/batch" --test-threads=3 > "$dest/log"
grep -q '6 ignored' "$dest/log"
grep -q '1 passed; 0 failed' "$dest/log"
grep -q 'skipped: not configured' "$dest/log"
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/tests"
test "$("$dest/tests" --list --ignored |grep -c ': test$')" -eq 3
if "$dest/tests" --ignored > "$dest/forced" 2>&1; then exit 1; fi
grep -q '3 failed' "$dest/forced"
sed "s/fn():bool => true/fn():bool => false/" "$dest/ExampleTest.php" > "$dest/EnabledTest.php"
php migration/unit-batch.php "$dest/enabled" --preserve-inactive "$dest/EnabledTest.php"
rustc --edition 2021 -Dwarnings "$dest/enabled/tests.rs" -o "$dest/enabled/run"
if "$dest/enabled/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '1 passed; 1 failed' "$dest/errors"
