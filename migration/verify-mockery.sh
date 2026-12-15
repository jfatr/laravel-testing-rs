#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="${1:?Supply an absolute Composer autoload path with Mockery installed}"
cat > "$dest/example.php" <<'PHP'
<?php
use Mockery as M;
test('checks calls when the case ends', function () {
    $counter = M::mock();
    $counter->shouldReceive('next')->once()->with(M::type('int'))->andReturn(42);
    $counter->shouldNotReceive('reset');
    expect($counter->next(1))->toBe(42);
});
PHP
php migration/unit.php "$dest/example.php" "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_REPORT_MOCKERY=1 "$dest/out/run" 2>"$dest/count"
grep -qx "Mockery expectations: 2" "$dest/count"
# The Rust assertion still passes but the unfulfilled expectation must fail.
sed 's/once()/twice()/' "$dest/example.php" > "$dest/mutant.php"
php migration/unit.php "$dest/mutant.php" "$dest/bad"
rustc --edition 2021 --test -D warnings "$dest/bad/tests.rs" -o "$dest/bad/run"
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'InvalidCountException' "$dest/log"
grep -q '1 failed' "$dest/log"
