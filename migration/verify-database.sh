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
