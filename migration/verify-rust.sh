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
    composer require laravel/octane:^2 staudenmeir/eloquent-json-relations franzose/closure-table spatie/laravel-translatable --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 laravel-json-api/testing -W --no-interaction --quiet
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
# The database that no test and no program of theirs may use.
echo 'DB_DATABASE=of_development' >> app/.env

suite() { "$bin" laravel-test suite "$@"; }
php "$fixtures/../casts.php" app "$fixtures/../../runner/factories.php"
# A command that only its run can build, and that no test uses.
mkdir -p app/app/Console/Commands
cat > app/app/Console/Commands/Unbuilt.php <<'PHP'
<?php

namespace App\Console\Commands;

use Illuminate\Console\Command;
use Symfony\Component\Console\Attribute\AsCommand;

#[AsCommand(name: 'unbuilt')]
class Unbuilt extends Command
{
    public function __construct()
    {
        throw new \RuntimeException('UNBUILT_TOKEN is not set');
    }
}
PHP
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
cases=364 rows=372
suite translate
suite contexts
suite pipeline --output out | tee php.log
grep -q "$cases passed, 0 skipped, 0 failed of $cases cases" php.log
# Its build goes with the folder, wherever the caller keeps the others.
rust() { env -u CARGO_BUILD_BUILD_DIR "$bin" laravel-test suite rust "$@"; }
rust | tee rust.log
grep -q "test result: ok. $cases passed; 0 failed; 0 ignored" rust.log
# A case declared as one that doesn't apply is told apart there, and runs in PHP. A name without a case is an error.
apart() { { cat laravel-testing.toml; printf '\n[[rust.not_applicable]]\ntests = "tests/Feature/FactoryTest.php"\nname = "%s"\nreason = "its events are of PHP"\n' "$1"; } > apart.toml; }
apart 'goes through the create() of the factory'
if rust --config apart.toml > apart.log 2>&1; then cat apart.log; exit 1; fi
grep -q 'matches no case' apart.log || { cat apart.log; exit 1; }
apart 'it goes through the create() of the factory'
# A case that skips itself is none of those that passed, on both.
cp skips/SkippedTest.php app/tests/Feature/
suite translate
suite contexts
suite pipeline --config apart.toml --output apart-out | grep "$cases passed, 1 skipped, 0 failed of $((cases+1)) cases"
rust --config apart.toml | tee apart.log
grep -q "test result: ok. $((cases-1)) passed; 1 skipped; 0 failed; 0 ignored" apart.log
grep -q "^Rust backend: $((cases-1)) passed, 1 skipped, 0 failed of $cases cases" apart.log
grep -q '^- tests/Feature/SkippedTest.php: it waits for a service that is not here: no service here$' apart.log
rm app/tests/Feature/SkippedTest.php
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
cp data/Elsewhere.php app/tests/
cp app/config/app.php app.php
cp app/config/database.php database.php
sed "s|'timezone' => 'UTC'|'timezone' => 'Europe/Madrid'|" app.php > app/config/app.php
sed "s|'sslmode' =>|'timezone' => 'Europe/Madrid', 'sslmode' =>|" database.php > app/config/database.php
grep -q Madrid app/config/app.php && grep -q Madrid app/config/database.php
# The column of a shared table that says whose row it is, which no test names.
echo "<?php return ['models' => ['tenant' => App\\Models\\Team::class, 'tenant_key_column' => 'team_of_the_row'], 'bootstrappers' => []];" > app/config/tenancy.php
{ echo 'rust_data = true'; cat laravel-testing.toml; } > data.toml
suite translate
suite contexts
env -u CARGO_BUILD_BUILD_DIR LARAVEL_TESTING_RS_DATA_CHECK=1 "$bin" laravel-test suite test --config data.toml --output data-out | tee data.log
grep -q "$rows passed, 0 skipped, 0 failed of $rows cases" data.log
# The questions are those of a model with a global scope, of another connection, with a prefix and without its row. One
# factory gives a column whose mutator has no Rust form there.
grep -qE '^Factories: [1-9][0-9]* in Rust, 9 in PHP\. Questions about the rows: [1-9][0-9]* in Rust, 6 in PHP' data.log
if grep -q 'Differs' data.log; then exit 1; fi
grep -rq --include='*.rs' '"tenancy.models.tenant_key_column", .*team_of_the_row' .laravel-test
rm app/tests/Feature/RowsTest.php app/config/tenancy.php
mv factory.php app/database/factories/UserFactory.php
rm app/database/migrations/2026* app/database/factories/{Team,Badge}Factory.php app/app/Models/{Team,Badge}.php app/tests/Elsewhere.php
mv app.php database.php app/config/

# Cases that expect of a fake what the application didn't do fail on both. Those that ask what
# laravel-rust's fakes don't tell pass on PHP and need it on Rust.
cp fakes/*.php app/tests/Feature/
suite translate
suite contexts
if suite pipeline --output fakes-out tests/Feature/FailingFakesTest.php tests/Feature/ImportedNamesTest.php tests/Feature/NeedsPhpTest.php > php-fakes.log 2>&1; then cat php-fakes.log; exit 1; fi
grep -q '106 passed, 0 skipped, 30 failed of 136 cases' php-fakes.log || { cat php-fakes.log; exit 1; }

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
# Without the place that the project has for a double of the commands.
sed '/"Artisan::double"/d' helpers.rs > helpers.new && mv helpers.new helpers.rs
# In one run, which compiles the four files once.
if rust tests/Feature/FailingFakesTest.php tests/Feature/ImportedNamesTest.php tests/Feature/NeedsPhpTest.php tests/Feature/ClosedConnectionTest.php > fails.log 2>&1; then cat fails.log; exit 1; fi
found() { [[ $(grep -cE "$2" fails.log) == "$1" ]] || { cat fails.log; echo "Expected $1 of: $2"; exit 1; }; }
found 1 'test result: FAILED\. 0 passed; 137 failed; 0 ignored'
found 1 "^it .*: the PostgreSQL server closed the case's connection"
found 25 '^it .*: (assertion .* failed: )?(Notification::)?assert[A-Za-z]+(\(\):| at PHP line)'
# What the page answered takes lines of its own between the name of the case and this.
found 1 '\[last request: GET /api/rate -> 500: .+\]$'
found 1 '^it .*: Method critical\(\) should be called exactly 1 times but called 0 times'
found 1 "^it .*: the application in Rust lacks the class App.Support.Counter: register it in the project's helpers \(resolve\(Counter\)\)"
found 1 "^it .*: the application in Rust lacks the method Till->total\(\): register it in the project's helpers"
found 1 "^it expects no command .*: the application in Rust lacks the method Artisan::double: register it in the project's helpers \(Artisan::shouldReceive\)"
found 1 '^Of 137 that failed, [0-9]+ need PHP, 3 lack a class of the application in Rust and [0-9]+ fail for another reason'
found 1 '^it fails in what it leaves for the end: .*It ends badly'
found 4 '^it .*: needs PHP \(.* with a callback'
found 8 '^it .*: needs PHP \(the application dispatched .* may let run'
found 2 "^it .*: needs PHP \(.* doesn't tell the PHP class of"
found 2 '^it .*: needs PHP \(.*Bus::fake\(\).* after the application dispatched'
found 3 '^it .*: needs PHP \((Check|Tidy)Account is unique'
found 7 "^it .*: needs PHP \(.*(which have one short name|their names don't tell)"
found 1 '^it runs a command .*: the application in Rust has no command `inspire`, which'
found 3 '^it .*: needs PHP \(.* reads a binding of a query'
found 3 '^it .*: needs PHP \(->(cursor|lazy)\(\) that is kept'
found 1 '^it .*: needs PHP \(->increment\(\) of Draft, whose listener changes the model'
found 3 '^it .*: needs PHP \(->.* of a relation that has a row attached twice'
found 1 '^it .*: needs PHP \(->timestamps = true of Visit, whose dates are off'
found 4 '^it .*: needs PHP \(the rule ".*" of a validator'
found 1 '^it .*: needs PHP \(has\(\) of the relation newestReading of Dial'
found 1 '^it .*: needs PHP \(the relation pastReading of Meter'
found 1 '^it .*: needs PHP \(the title of SaidLetter, which reads its texts'
found 1 '^it .*: needs PHP \(.*a query after ->each\(\), which leaves'
found 1 '^it .*: needs PHP \(->groupBy\(\) of a query inside another'
found 2 '^it .*: needs PHP \(.*whether two queries, or two requests, are equal'
found 1 '^it .*: needs PHP \(a loose comparison\): .*clone'
found 1 '^it .*: needs PHP \(.*what the test keeps in Context'
found 1 '^it .*: needs PHP \(.*after the application ran'
found 1 '^it .*: needs PHP \(the headers of an upload that the function of buildTemporaryUploadUrlsUsing\(\) gives'
found 1 '^it .*: needs PHP \(.*a clone of \$this->jsonApi\(\)'
found 1 '^it .*: needs PHP \(.*seal\(\)'
found 1 '^it .*: needs PHP \(.*->named\(\) of a double that expects none'
found 1 '^it .*: needs PHP \(the message of the rule boolean has more than its field'
found 1 '^it .*: needs PHP \(a message of a validator for one field'
found 1 '^it .*: needs PHP \(Chapter runs PHP on created: App\\Observers\\ChapterObserver@created, which stops at what the container gives for PageNumbers: the application has one of it for everybody, which keeps .asked\); then it failed: '
found 1 '^it .*: needs PHP \(Counted runs PHP on creating: .*, which stops at the class App\\Support\\Tally, which has the static property .count, which other code may have changed\); then it failed: '
found 1 '^it .*: needs PHP \(Closed runs PHP on creating: .*, which stops at the event VolumeClosed of a listener: a listener of the application hears it\); then it failed: '
found 1 '^it .*: needs PHP \(Timed runs PHP on creating: .*, which stops at the JSON of an array with a moment, which may be a date or its text\); then it failed: '
found 1 '^it .*: needs PHP \(the listener that the test gives to User::creating\(\) changes the model'
found 1 '^it .*: needs PHP \(app\(\)->afterResolving\(\) of RenameRequest: the application in Rust locked and wrote nothing'
found 1 '^it .*: needs PHP \(expectsDatabaseQueryCount\(\) of a case that makes queries of its own'
found 1 '^it .*: needs PHP \(->expectsQuestion\(\) of the command accounts:greet'
found 1 '^it .*: needs PHP \(->getOriginal\(\) of email, which has an accessor'
found 2 '^it .*: .*needs a text that is not empty'
found 1 '^it asks a relation .*: needs PHP \(->ownVisits\(\)'
found 2 '^it .*: needs PHP \(.*Ticket->notes has the cast Labels'
found 2 '^it .*: needs PHP \(whether Parcel has its relation owner loaded'
found 2 '^it reads a collection .*: needs PHP \(an array or a collection that the application wrote in the cache'
found 1 '^it reads a case .*: needs PHP \(a text, a date or a case of an enum that the application wrote in the cache'
found 1 '^it keeps a date: .*needs PHP \(Cache::put\(\) of'
found 1 '^it reads what the constructor .*: needs PHP \(->seat of SeatTaken is not set'
found 1 '^it asks a relation of two tables .*: needs PHP \(->getQuery\(\) of a relation of Label that reads the columns of two tables'
found 1 '^it asks for the query in the function .*: needs PHP \(->getQuery\(\) of the query that a scope or a function of a relation gets'
found 1 '^it makes a model that says its own key: needs PHP \(->incrementing of Draft, which says how it gets its key'
found 1 '^it listens to the failure of a job: needs PHP \(Event::listen\(\) of a job that fails'
found 1 '^it listens to a job that runs at once: needs PHP \(a dispatchSync\(\) of RenameAccount while the test listens'
found 1 '^it gives a class that is no double .*: needs PHP \(the listener HearDraft@handle that the test gives, which is no double'
found 1 '^it runs a job with two parameters of one model: needs PHP \(the job .*MergeAccounts has user_id, which MergeAccounts'
found 6 '^it .*: needs PHP \(the relation .* of Gauge has conditions or an order'
found 1 '^it asks for a relation by a column that is null: needs PHP \(the relation namedReadings of Gauge compares a column with ->name'
found 1 '^it runs a batch with a function for its end: needs PHP \(->then\(\) of a batch without Bus::fake\(\): its row has the closure serialized'
found 1 '^it runs a batch whose job asks for it: needs PHP \(.* of WatchAccount, which asks for its batch'
found 1 '^it counts the queries of a batch: needs PHP \(a batch without Bus::fake\(\) while the test counts or hears the queries'
found 1 '^it fails in a batch: needs PHP \(a job of a batch that fails: '
found 1 '^it .*: needs PHP \(the default of the relation computedReading of Gauge'
found 1 '^it runs a method that begins as a relation: '
found 1 '^it .*: needs PHP \(Notification::assertNotSentTo\(\): several rows of users have the mail address'
found 1 '^it .*: needs PHP \(->save\(\) of Keepsake, which is its own'
found 1 '^it .*: needs PHP \(->forceDelete\(\) of Keeper, which has a delete\(\) of its own'
found 1 '^it .*: needs PHP \(Log::critical\(\) of the application, which'
found 1 '^it .*: needs PHP \(Queue::push\(\) with Bus::fake\(\)'
found 1 '^it .*: needs PHP \(the type that PHP reads in the content of card\.txt'

# What a case leaves of its lost connection is not of the next one, and one that skips itself is told from one that passed.
mv app/tests/Feature/ClosedConnectionTest.php .
cp lost/NextCasesTest.php app/tests/Feature/
suite translate
if rust --workers 1 tests/Feature/NextCasesTest.php > next.log 2>&1; then cat next.log; exit 1; fi
grep -q 'test result: FAILED\. 1 passed; 1 skipped; 1 failed; 0 ignored' next.log || { cat next.log; exit 1; }
grep -q '^Tests that were skipped: 1$' next.log || { cat next.log; exit 1; }
grep -q '^- tests/Feature/NextCasesTest.php: it skips itself: offline$' next.log || { cat next.log; exit 1; }
rm app/tests/Feature/NextCasesTest.php
mv ClosedConnectionTest.php app/tests/Feature/
suite translate

# A schema that doesn't load: the error says which statement fails, once, and never has the schema.
awk '{ print } /^crate = / { print "schema = \"broken.sql\"" }' laravel-testing.toml > broken.toml
broken() {
    { cat good.sql; printf '\nSELECT 1;\n%s\n' "$1"; } > broken.sql
    line=$(($(grep -n '^SELECT 1;' broken.sql | cut -d: -f1) + 1))
    if rust --config broken.toml tests/Feature/FailingFakesTest.php tests/Feature/ClosedConnectionTest.php > fails.log 2>&1; then cat fails.log; exit 1; fi
    if grep -q 'CREATE TABLE public' fails.log; then echo "The error has the schema"; exit 1; fi
}
cp .laravel-test/rust/schema.sql good.sql
broken 'CREATE TABLE broken (id no_such_type);'
found 1 "^broken.sql doesn't load: type \"no_such_type\" does not exist"
found 1 "^LINE $line: CREATE TABLE broken \(id no_such_type\)"
# The rows of a schema are nobody's to read: neither what a key has twice nor a value that isn't of its column.
for row in "(1, 'ann@example.org', 2), (1, 'bob@example.org', 3)" "
(1, 'ann@example.org', 'secret')"; do
    broken "CREATE TABLE people (id int PRIMARY KEY, mail text, age int); INSERT INTO people (id, mail, age) VALUES $row;"
    found 1 "^broken.sql doesn't load: (duplicate key value violates unique constraint \"people_pkey\"|invalid input syntax for type integer, at line $((line+1)))$"
    if grep -qE 'example\.org|secret|\(id\)=' fails.log; then cat fails.log; echo "The error has the data of a row"; exit 1; fi
done
# One that fails only in the database of the cases: the first case says more than the others.
broken "DO \$\$ BEGIN
    IF current_database() LIKE '%\_rust%' THEN CREATE TABLE broken (id no_such_type); END IF;
END \$\$;"
failed=$(grep -cE '^test .* FAILED$' fails.log || true)
[[ $failed -gt 1 ]] || { cat fails.log; exit 1; }
found 1 "schema.sql doesn't load: type \"no_such_type\" does not exist, at line $line: DO \\$\\$ BEGIN …"
found $((failed-1)) "schema.sql doesn't load: type \"no_such_type\" does not exist \(another case of this run says more\)"
echo "Verified $cases cases on PHP and on laravel-rust with PostgreSQL, one that does not apply to Rust, $rows on PHP with their rows in Rust, that wrong counts of a fake and a lost connection fail their cases, that a schema that does not load says which statement fails, and that what a fake does not tell needs PHP"
