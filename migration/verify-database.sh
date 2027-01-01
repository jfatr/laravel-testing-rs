#!/usr/bin/env bash
# Requires a Laravel test autoloader with Faker and SQLite. No application DB is opened.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export LARAVEL_AUTOLOAD="${1:?Pass an absolute path to the Laravel test autoloader}"
export UNIT_BOOTSTRAP="$PWD/migration/fixtures/database-bootstrap.php"
php migration/unit.php migration/fixtures/Database.php "$dest/out"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run" --test-threads=2
sed -e "s/DatabaseCount(Account::class,1)/DatabaseCount(Account::class,2)/" -e "s/QueryCount(2,/QueryCount(3,/" migration/fixtures/Database.php > "$dest/incorrect.php"
php migration/unit.php "$dest/incorrect.php" "$dest/bad"
rustc --edition 2021 --test -D warnings "$dest/bad/tests.rs" -o "$dest/bad/run"
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'assertDatabaseCount at PHP line' "$dest/log"
grep -q 'Expected 3 database queries, observed 2' "$dest/log"
# The error lists the queries it counted.
grep -A2 'observed 2' "$dest/log" | grep -c '^  select' | grep -qx 2
grep -q '1 passed; 2 failed' "$dest/log"
