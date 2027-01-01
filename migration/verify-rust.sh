#!/usr/bin/env bash
# Run one Pest suite against a Laravel application and against its port to laravel-rust, both on
# PostgreSQL. tests/php_functions.rs compares the PHP functions of migration/unit/backend.rs with PHP.
# Usage: PATH="/path/to/postgresql/bin:$PATH" bash migration/verify-rust.sh
# It needs initdb, pg_ctl, psql and pg_dump, PHP 8.4 or later with pdo_pgsql, Composer, cargo and
# rustfmt. The PostgreSQL server is its own and goes with it. KEEP=1 keeps the folder.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
cleanup() {
    if [[ -f $work/pg/postmaster.pid ]]; then pg_ctl -D "$work/pg" -m immediate stop >/dev/null || true; fi
    if [[ "${KEEP:-0}" == 1 ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi
}
trap cleanup EXIT

fixtures=$PWD/migration/fixtures/rust-backend
port=$(php -r '$s=stream_socket_server("tcp://127.0.0.1:0"); echo substr(strrchr(stream_socket_get_name($s,false),":"),1);')

skeleton() (
    set -e
    cd "$work"
    composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
    cd app
    rm -rf tests/Unit/* tests/Feature/*
    composer remove --dev phpunit/phpunit --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 staudenmeir/eloquent-json-relations franzose/closure-table --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet
)
skeleton &
skeleton=$!
initdb -U suite -D "$work/pg" -A trust --no-locale -E UTF8 >/dev/null
pg_ctl -D "$work/pg" -l "$work/pg.log" -o "-h 127.0.0.1 -k '' -p $port" -w start >/dev/null || { cat "$work/pg.log"; exit 1; }
cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
wait "$skeleton"

cd "$work"
cp -R "$fixtures/." .
mkdir translated
# The runner and `suite rust` read the connection here; the tests' process gets it from [env].
cat >> app/.env <<ENV

DB_CONNECTION=pgsql
DB_HOST=127.0.0.1
DB_PORT=$port
DB_USERNAME=suite
DB_PASSWORD=
ENV
cp app/.env app/.env.testing

suite() { "$bin" laravel-test suite "$@"; }
# SQLite executes the SQL Rust prepared on the case's PDO, including databases in memory.
cp data/SqliteRowsTest.php app/tests/Feature/
sqlite_case=tests/Feature/SqliteRowsTest.php
if (cd app && DB_CONNECTION=sqlite DB_DATABASE=:memory: vendor/bin/pest "$sqlite_case" --log-events-text ../sqlite-pest-events.log > ../sqlite-pest.log 2>&1); then
    cat sqlite-pest.log
    exit 1
fi
[[ $(grep -c "^Test Passed (" sqlite-pest-events.log) -eq 3 ]]
[[ $(grep -c "^Test Failed (" sqlite-pest-events.log) -eq 1 ]]
for database in :memory: testing.sqlite; do
    { echo 'rust_data = true'; sed -e 's/port_testing/'"$database"'/' -e 's/"pgsql"/"sqlite"/' laravel-testing.toml; } > sqlite.toml
    if LARAVEL_TESTING_RS_DATA_CHECK=1 suite test --config sqlite.toml --output sqlite-out "$sqlite_case" > sqlite.log 2>&1; then
        cat sqlite.log
        exit 1
    fi
    grep -q '3 passed, 0 skipped, 1 failed of 4 cases' sqlite.log || { cat sqlite.log; exit 1; }
    grep -q 'Failed: .*fails an incorrect SQLite count' sqlite.log
    grep -qE 'Factories: 0 in Rust, 1 in PHP\. Questions about the rows: [1-9][0-9]* in Rust, 3 in PHP' sqlite.log
    grep -q 'the database assertion names a connection' sqlite.log
    grep -q 'SQLite table or column name requires' sqlite.log
    if grep -q 'Differs:' sqlite.log; then cat sqlite.log; exit 1; fi
done
rm app/tests/Feature/SqliteRowsTest.php

# The cases that run on both, and the ones with their rows in Rust: the only place to change for a new one.
cases=99 rows=105
suite translate
suite contexts
suite pipeline --output out | tee php.log
grep -q "$cases passed, 0 skipped, 0 failed of $cases cases" php.log
# Its build goes with the folder, wherever the caller keeps the others.
rust() { env -u CARGO_BUILD_BUILD_DIR "$bin" laravel-test suite rust "$@"; }
rust | tee rust.log
grep -q "test result: ok. $cases passed; 0 failed; 0 ignored" rust.log
# An inherited relation builder must not record a column based on the inspector's temporary path.
facts=$(find .laravel-test/application -path '*/rust-*/facts/app.rs' -print)
grep -Fq '"notifiable", "notifiable_type", "notifiable_id"' "$facts"
if grep -Fq ', "morphTo", ' "$facts"; then
    echo 'The inherited morphTo helper was exported as a model relation' >&2
    exit 1
fi
# Reloading an edited [rust] schema also replaces objects outside public.
schema_template=lt_app_00000000000000000000000000000000
for value in 1 2; do
    printf 'CREATE SCHEMA billing; CREATE TABLE billing.items (value int); INSERT INTO billing.items VALUES (%s);\n' "$value" > billing.sql
    (cd app && APP_ENV=testing DB_DATABASE=$schema_template php "$fixtures/../../runner/browser-schema.php" load "$work/billing.sql")
    [[ $(psql -h 127.0.0.1 -p "$port" -U suite -d "$schema_template" -Atc 'SELECT value FROM billing.items') == "$value" ]]
done
# A case declared as one that doesn't apply is told apart there, and runs in PHP. A name without a case is an error.
apart() { { cat laravel-testing.toml; printf '\n[[rust.not_applicable]]\ntests = "tests/Feature/FactoryTest.php"\nname = "%s"\nreason = "its events are of PHP"\n' "$1"; } > apart.toml; }
apart 'goes through the create() of the factory'
if rust --config apart.toml > apart.log 2>&1; then cat apart.log; exit 1; fi
grep -q 'matches no case' apart.log || { cat apart.log; exit 1; }
apart 'it goes through the create() of the factory'
suite pipeline --config apart.toml --output apart-out | grep "$cases passed, 0 skipped, 0 failed of $cases cases"
rust --config apart.toml | tee apart.log
grep -q "test result: ok. $((cases-1)) passed; 0 failed; 0 ignored" apart.log
grep -q '^- 1 of tests/Feature/FactoryTest.php ("it goes through the create() of the factory"): its events are of PHP' apart.log
rm app/tests/Feature/FactoryTest.php

# The application in PHP and the rows of its tests in Rust, but for the ones that the factory goes on with after it
# creates them, those whose events a case hears, and those with a state that reads what only PHP has as the test gave it.
cp data/RowsTest.php app/tests/Feature/
cp app/database/factories/UserFactory.php factory.php
cp data/UserFactory.php app/database/factories/
cp data/{Team,Badge}Factory.php app/database/factories/
cp data/{Team,Badge}.php app/app/Models/
cp data/2026*.php app/database/migrations/
cp app/config/app.php app.php
cp app/config/database.php database.php
sed "s|'timezone' => 'UTC'|'timezone' => 'Europe/Madrid'|" app.php > app/config/app.php
sed "s|'sslmode' =>|'timezone' => 'Europe/Madrid', 'sslmode' =>|" database.php > app/config/database.php
grep -q Madrid app/config/app.php && grep -q Madrid app/config/database.php
{ echo 'rust_data = true'; cat laravel-testing.toml; } > data.toml
suite translate
suite contexts
env -u CARGO_BUILD_BUILD_DIR LARAVEL_TESTING_RS_DATA_CHECK=1 "$bin" laravel-test suite test --config data.toml --output data-out | tee data.log
grep -q "$rows passed, 0 skipped, 0 failed of $rows cases" data.log
grep -qE '^Factories: [1-9][0-9]* in Rust, 6 in PHP\. Questions about the rows: [1-9][0-9]* in Rust, 0 in PHP' data.log
if grep -q 'Differs' data.log; then exit 1; fi
rm app/tests/Feature/RowsTest.php
mv factory.php app/database/factories/UserFactory.php
rm app/database/migrations/2026* app/database/factories/{Team,Badge}Factory.php app/app/Models/{Team,Badge}.php
mv app.php database.php app/config/

# Cases that expect of a fake what the application didn't do fail on both. Those that ask what
# laravel-rust's fakes don't tell pass on PHP and need it on Rust.
cp fakes/*.php app/tests/Feature/
suite translate
suite contexts
if suite pipeline --output fakes-out tests/Feature/FailingFakesTest.php tests/Feature/ImportedNamesTest.php tests/Feature/NeedsPhpTest.php > php-fakes.log 2>&1; then cat php-fakes.log; exit 1; fi
grep -q '32 passed, 0 skipped, 23 failed of 55 cases' php-fakes.log || { cat php-fakes.log; exit 1; }

# An application in Rust that keeps the language it answers in elsewhere leaves APP_LOCALE as it was: nobody chose that one.
cp language/LanguageTest.php app/tests/Feature/
sed '/^\[rust.env\]/,$s/"es"/"en"/' laravel-testing.toml > language.toml
grep -q '"en"' language.toml
suite translate
suite contexts
suite pipeline --output language-out tests/Feature/LanguageTest.php | grep '1 passed, 0 skipped, 0 failed of 1 cases'
rust --config language.toml tests/Feature/LanguageTest.php | tee language.log
grep -q 'test result: ok. 1 passed; 0 failed; 0 ignored' language.log
rm app/tests/Feature/LanguageTest.php

# A case whose connection the server closes has lost its rows: it fails, though it finds none.
cp lost/ClosedConnectionTest.php app/tests/Feature/
suite translate
export PGHOST=127.0.0.1 PGPORT=$port PGUSER=suite
# In one run, which compiles the four files once.
if rust tests/Feature/FailingFakesTest.php tests/Feature/ImportedNamesTest.php tests/Feature/NeedsPhpTest.php tests/Feature/ClosedConnectionTest.php > fails.log 2>&1; then cat fails.log; exit 1; fi
found() { [[ $(grep -cE "$2" fails.log) == "$1" ]] || { cat fails.log; echo "Expected $1 of: $2"; exit 1; }; }
found 1 'test result: FAILED\. 0 passed; 56 failed; 0 ignored'
found 1 "^it .*: the PostgreSQL server closed the case's connection"
found 23 '^it .*: (assertion .* failed: )?(Notification::)?assert[A-Za-z]+(\(\):| at PHP line)'
found 4 '^it .*: needs PHP \(.* with a callback'
found 8 '^it .*: needs PHP \(the application dispatched .* may let run'
found 2 "^it .*: needs PHP \(.* doesn't tell the PHP class of"
found 2 '^it .*: needs PHP \(.*Bus::fake\(\).* after the application dispatched'
found 4 "^it .*: needs PHP \(.*(which have one short name|their names don't tell)"
found 1 '^it runs a command .*: the application in Rust has no command `inspire`, which'
found 2 '^it .*: needs PHP \(.* reads a binding of a query'
found 1 '^it .*: needs PHP \(->timestamps = true of Visit, whose dates are off'
found 4 '^it .*: needs PHP \(the rule ".*" of a validator'
found 1 '^it .*: needs PHP \(has\(\) of the relation newestReading of Dial'
found 1 '^it .*: needs PHP \(the relation pastReading of Meter'
found 1 '^it .*: needs PHP \(the message of the rule boolean has more than its field'
found 1 '^it .*: needs PHP \(a message of a validator for one field'
echo "Verified $cases cases on PHP and on laravel-rust with PostgreSQL, one that does not apply to Rust, $rows on PHP with their rows in Rust, that wrong counts of a fake and a lost connection fail their cases, and that what a fake does not tell needs PHP"
