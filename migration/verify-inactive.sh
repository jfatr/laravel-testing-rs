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
grep -qF '#[ignore = "skip `disabled` → nested closed"]' "$dest/out/tests.rs"
if "$dest/tests" --ignored > "$dest/forced" 2>&1; then exit 1; fi
grep -q '3 failed' "$dest/forced"
sed "s/fn():bool => true/fn():bool => false/" "$dest/ExampleTest.php" > "$dest/EnabledTest.php"
php migration/unit-batch.php "$dest/enabled" --preserve-inactive "$dest/EnabledTest.php"
rustc --edition 2021 -Dwarnings "$dest/enabled/tests.rs" -o "$dest/enabled/run"
if "$dest/enabled/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '1 passed; 1 failed' "$dest/errors"

# Conditional registration uses a real provider, including a negative assertion.
printf '<?php return new stdClass;' > "$dest/boot.php"
export UNIT_BOOTSTRAP="$dest/boot.php"
for mode in empty full broken; do
    case "$mode" in
        empty) rows='[]' ;;
        full) rows="['alpha'=>1,'beta'=>2]" ;;
        broken) rows="['gamma'=>0]" ;;
    esac
    cat > "$dest/$mode.php" <<'PHP'
<?php
function discoverRows(): array { return ROWS; }
$rows=discoverRows();
if ($rows===[]) {
    test('no rows',function(){ $this->markTestSkipped('nothing configured'); });
} else {
    foreach ($rows as $name=>$row) {
        test("positive {$name}",function() use ($row) { expect($row)->toBeGreaterThan(0); });
    }
}
PHP
    sed "s/ROWS/$rows/" "$dest/$mode.php" > "$dest/case.php"
    php migration/unit-batch.php "$dest/$mode" --preserve-inactive "$dest/case.php" || { cat "$dest/$mode/report.json"; exit 1; }
    rustc --edition 2021 -Dwarnings "$dest/$mode/tests.rs" -o "$dest/$mode/run"
    status=0
    "$dest/$mode/run" > "$dest/$mode/log" 2>&1 || status=$?
    case "$mode" in
        empty) test "$status" = 0; grep -q '2 ignored' "$dest/$mode/log" ;;
        full) test "$status" = 0; grep -q '1 passed; 0 failed' "$dest/$mode/log" ;;
        broken) test "$status" != 0; grep -q '1 failed' "$dest/$mode/log" ;;
    esac
done
