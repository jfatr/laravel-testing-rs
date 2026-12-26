#!/usr/bin/env bash
# Run random Pest programs with Pest and translated, and compare each case: its result and
# the line of its failure. First, migration/fuzz/KnownTest.php: what was translated wrong once.
# Usage: bash migration/verify-fuzz.sh
# SEED=1 FILES=4 CASES=60 are the programs, the same ones every time. Another SEED gives others.
# It needs PHP 8.5 with pdo_sqlite, Composer, cargo and rustfmt. KEEP=1 keeps the folder, whose
# programs `php migration/fuzz/reduce.php` makes smaller.
set -euo pipefail
cd "$(dirname "$0")/.."
fuzz=$PWD/migration/fuzz
work=$(mktemp -d)
cleanup() { if [[ "${KEEP:-0}" == 1 ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi; }
trap cleanup EXIT

skeleton() (
    set -e
    cd "$work"
    composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
    cd app
    rm -rf tests/Unit/* tests/Feature/*
    composer remove --dev phpunit/phpunit --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet
)
skeleton &
skeleton=$!
if [[ -z "${CARGO_LARAVEL_TEST:-}" ]]; then
    cargo build --locked --bin cargo-laravel-test
    CARGO_LARAVEL_TEST=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
fi
export CARGO_LARAVEL_TEST
wait "$skeleton"

mkdir "$work/translated" "$work/app/app/Fz"
cp "$fuzz"/app/*.php "$work/app/app/Fz/"
printf "<?php\n\npest()->extend(Tests\\TestCase::class)->in('Feature', 'Unit');\n" > "$work/app/tests/Pest.php"
cat > "$work/laravel-testing.toml" <<'TOML'
root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "fuzz_testing"
workers = 2
codegen = "llvm"
timeout = 20

[translate]
helpers = ["tests/Pest.php"]
sources = ["app/Fz"]

[env]
DB_CONNECTION = "sqlite"
CACHE_STORE = "array"
SESSION_DRIVER = "array"
QUEUE_CONNECTION = "sync"
MAIL_MAILER = "array"
TOML

compare() { php "$fuzz/compare.php" "$work" | tee "$work/log"; }
cp "$fuzz/KnownTest.php" "$work/app/tests/Feature/"
compare
# All of them are translated, and those that have to fail do.
grep -qE '^[0-9]+ cases compared \(\{"fail":[0-9]+,.*, 0 different, 0 programs refused' "$work/log"
rm "$work/app/tests/Feature/KnownTest.php"
php "$fuzz/generate.php" "${SEED:-1}" "${FILES:-4}" "${CASES:-60}" "$work/app/tests/Feature" "$work/app/vendor/autoload.php"
compare
grep -q '"fail":' "$work/log"
