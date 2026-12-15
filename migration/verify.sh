#!/usr/bin/env bash
# Runs only the bundled, trusted Pest example. Leave sources untouched.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
suite="migration_control_$$"
test ! -e "tests/$suite.rs"
test ! -e "tests/$suite.rs.json"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$suite.rs" "tests/$suite.rs.json"' EXIT
php migration/test.php
cargo laravel-test migrate baseline/tests/ParityTest.php "tests/$suite.rs"
cmp "tests/$suite.rs" tests/migrated.rs
cmp "tests/$suite.rs.json" tests/migrated.rs.json
mkdir -p results8
cargo laravel-test compare baseline baseline/tests/ParityTest.php migrated "$dest/check.json"
cp "$dest/check.json" results8/check.json
# A false assertion must affect precisely the migrated pair, while Pest stays green.
sed 's/"Button Pressed"/"Deliberate mismatch"/' "tests/$suite.rs" > "$dest/changed"
cp "$dest/changed" "tests/$suite.rs"
if cargo laravel-test compare baseline baseline/tests/ParityTest.php "$suite" "$dest/negative.json"; then
    echo "Missing comparison failure" >&2
    exit 1
fi
php -r '
$r=json_decode(file_get_contents($argv[1]),true,flags:JSON_THROW_ON_ERROR);
if ($r["success"] || array_column($r["cases"],"status")!==["discrepancy","matched","matched"]
    || $r["cases"][0]["pest"]!=="passed"
    || array_values($r["cases"][0]["backends"])!==["failed_or_missing","failed_or_missing"]) exit(1);
' "$dest/negative.json"
cp "$dest/negative.json" results8/negative.json
echo "Detected exactly the expected mismatch."
