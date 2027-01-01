#!/usr/bin/env bash
# The same browser tests, with their data in Rust, against an application in PHP and its port to laravel-rust:
# what they say against Pest, the rows that they write, differences planted in the port, models that change,
# a server that doesn't start, and 8 cases at once.
# Usage: bash migration/verify-browser-data.sh
# It needs PHP 8.4 or later with pdo_sqlite, Composer, Node with baseline's packages and browser, and cargo. It
# uses SQLite; for another database give DB_CONNECTION (pgsql, mysql or mariadb), DB_HOST, DB_PORT, DB_USERNAME
# and DB_PASSWORD of a user that creates databases. The first build takes some minutes. KEEP=1 keeps the folder, and WORK=/that/folder uses it again.
# BUILD=folder keeps what cargo builds, for the runs on other databases.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
fixtures=$root/migration/fixtures/browser-data
work=${WORK:-$(mktemp -d)}
# As the command says it: the temporary folder of macOS is behind a link.
work=$(cd "$work" && pwd -P)
made=
cleanup() {
    for name in $made; do databases "drop database $name" || echo "The database $name is left" >&2; done
    # Those of the command have the name of this folder: nobody uses them after it.
    if [[ $driver != sqlite && -z "${KEEP:-}${WORK:-}" ]]; then
        # Without a server each of the 48 cases makes its own.
        for name in $(template_of "$work" || true) $(template_of "$work/other" || true); do
            for copy in "$name" "$name"_{1..48}; do databases "drop database if exists $copy" || echo "The database $copy is left" >&2; done
        done
    fi
    if [[ -n "${KEEP:-}${WORK:-}" ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi
}
trap cleanup EXIT
driver=${DB_CONNECTION:-sqlite}
case $driver in pgsql) feature=postgres ;; mysql | mariadb) feature=mysql ;; *) feature=sqlite ;; esac

# A statement on the server of the DB_* of this script.
databases() {
    php -r '
        [$driver, $host, $port] = [getenv("DB_CONNECTION"), getenv("DB_HOST") ?: "127.0.0.1", getenv("DB_PORT")];
        $server = $driver === "pgsql" ? "pgsql:dbname=postgres" : "mysql:charset=utf8mb4";
        $pdo = new PDO("$server;host=$host".($port ? ";port=$port" : ""), getenv("DB_USERNAME") ?: null, getenv("DB_PASSWORD") ?: null);
        $pdo->exec($argv[1]);
    ' "$1"
}

# goes_back TEMPLATE COPY: what laravel_test.back() says after each statement in a new copy, and the rows that it leaves.
goes_back() {
    php -r '
        $open = static fn (string $database): PDO => new PDO("pgsql:host=".(getenv("DB_HOST") ?: "127.0.0.1").(getenv("DB_PORT") ? ";port=".getenv("DB_PORT") : "").";dbname=$database", getenv("DB_USERNAME") ?: null, getenv("DB_PASSWORD") ?: null, [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
        $server = $open("postgres");
        [, $template, $copy] = $argv;
        $rows = static fn (PDO $pdo): string => json_encode([$pdo->query("select * from tags order by id")->fetchAll(), $pdo->query("select last_value from pg_sequences where sequencename = \x27tags_id_seq\x27")->fetchAll()]);
        $insert = "insert into tags (name) values (\x27new\x27)";
        $replica = "set session_replication_role = replica";
        $same = [$insert, "truncate tags restart identity cascade", "$replica; $insert", "$replica; truncate tags cascade", "$replica; truncate tags restart identity cascade",
            "create temp table kept (id int)", "begin; create table kept (id int); rollback", "alter sequence tags_id_seq restart 70", "create table kept (id int); drop table kept"];
        $other = ["create table kept (id int)", "$replica; create table kept (id int)", "create schema kept", "create type kept as enum (\x27a\x27)", "create sequence kept",
            "alter table tags alter name set default \x27a\x27", "create function kept() returns int language sql as \x27select 1\x27"];
        foreach ([...$same, ...$other] as $at => $sql) {
            $server->exec("drop database if exists $copy with (force)");
            $server->exec("create database $copy template $template");
            $pdo = $open($copy);
            $before = $rows($pdo);
            if ($pdo->query("select count(*) from tags")->fetchColumn() === 0) throw new RuntimeException("The template has no row of tags");
            $open($copy)->exec($sql);
            $back = $pdo->query("select laravel_test.back()")->fetchColumn();
            // Without the event triggers a TRUNCATE is another shape.
            $told = $pdo->query("select told from laravel_test.known")->fetchColumn() || !str_contains($sql, "truncate");
            if ($back !== ($at < count($same) && $told)) throw new RuntimeException("back() says ".var_export($back, true)." after: $sql");
            if ($back && $rows($pdo) !== $before) throw new RuntimeException("Other rows after: $sql");
            if ($back && $pdo->query("select (select count(*) from laravel_test.touched) + (select count(*) from laravel_test.changed)")->fetchColumn() !== 0) throw new RuntimeException("Something is left to take back after: $sql");
            $pdo = null;
        }
    ' "$1" "$2"
}

# The database of the models of the folder $1, as its tests name it.
template_of() { grep -rhoE '^    pub const TEMPLATE: &str = "[^"]+' "$1/.laravel-test/browser/php" 2> /dev/null | head -1 | sed 's/.*"//'; }

if [[ ! -d $work/app/vendor ]]; then
    (
        export COMPOSER_ALLOW_SUPERUSER=1
        bash migration/skeleton.sh "$work/app" -- pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 pestphp/pest-plugin-browser:^5
        cd "$work/app"
        perl -pi -e "s/'timezone' => .*/'timezone' => 'Europe\/Madrid',/" config/app.php
        perl -ni -e 'print unless /DB_CONNECTION|DB_DATABASE/' phpunit.xml
        ln -sfn "$root/baseline/node_modules" node_modules
        rm -f database/migrations/*_create_personal_access_tokens_table.php
    )
fi
cp -R "$fixtures/app" "$fixtures/api" "$fixtures/laravel-testing.toml" "$work/"
cd "$work"
mkdir -p translated .cargo
# The applications, the copy of step 5 and the runs on other databases compile the same dependencies, which are most of
# the time of this script. They share one build of them, without optimization: no case asks how fast it runs.
cat > .cargo/config.toml <<TOML
[build]
build-dir = "${BUILD:-$work/build}"

[profile.dev.package."*"]
opt-level = 0
TOML
perl -pi -e "s/^default = .*/default = [\"$feature\"]/" api/Cargo.toml
cat > app/.env.testing <<ENV
APP_ENV=testing
APP_KEY=base64:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=
APP_DEBUG=true
DB_CONNECTION=$driver
DB_HOST=${DB_HOST:-127.0.0.1}
DB_PORT=${DB_PORT:-}
DB_USERNAME=${DB_USERNAME:-}
DB_PASSWORD=${DB_PASSWORD:-}
SESSION_DRIVER=file
CACHE_STORE=array
ENV
cp app/.env.testing app/.env
{
    sed '/^\[browser\]/,$d' laravel-testing.toml
    echo '[env]'
    grep '^DB_' app/.env.testing | sed 's/=\(.*\)/ = "\1"/'
    printf '\n[browser]\ncrate = "api"\nworkers = 8\n'
} > config.toml && mv config.toml laravel-testing.toml

mkdir -p driver
ln -sfn "$(command -v node)" driver/node
ln -sfn "$root/baseline/node_modules/playwright-core" driver/package
export PLAYWRIGHT_DRIVER_PATH=$work/driver PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0 APP_ENV=testing
unset AI_AGENT CLAUDECODE CLAUDE_CODE_CHILD_SESSION LARAVEL_TEST_BROWSER_ENGINE || true
export PAO_DISABLE=1
(cd "$root" && cargo build --locked --bin cargo-laravel-test)
bin=$(cd "$root" && cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
home=$work/.laravel-test/browser
browser() { "$bin" laravel-test suite browser "$@"; }
# What the report of a run says of each case, in lines of `verdict: case`.
verdicts() { php -r 'foreach (json_decode(file_get_contents($argv[1]))->cases as $case) echo $case->verdict, ": ", $case->case, "\n";' "$1" | sort; }
die() { echo "$*" >&2; exit 1; }
# compare NAME [ARGUMENT]...: the report in NAME.json, whether the cases pass or not.
compare() { local name=$1; shift; browser compare --report "$work/$name.json" "$@" > "$work/$name.log" 2>&1 || grep -q '^Error: Browser tests failed' "$work/$name.log" || { cat "$work/$name.log"; exit 1; }; verdicts "$work/$name.json" > "$work/$name.txt"; }
same() { diff "$1" "$2" || die "$3"; }

echo '1. Pest, with the rows that each case leaves'
rm -rf rows && mkdir -p rows/php rows/rust
if [[ $driver == sqlite ]]; then rm -f pest.sqlite && touch pest.sqlite; pest_database=$work/pest.sqlite; else
    # Pest empties it, so it is one that this script made: this fails if it is there.
    pest_database=laravel_testing_pest_$$_$RANDOM
    databases "create database $pest_database"
    made=$pest_database
fi
cat >> app/tests/Pest.php <<PHP
require_once '$fixtures/checks/rows.php';
pest()->afterEach(function () {
    file_put_contents('$work/rows/php/'.preg_replace('/\W+/', '_', preg_replace('/^it /', '', \$this->getPrintableTestCaseMethodName())).'.json', json_encode(rows(DB::connection()->getPdo(), app('encrypter')->getKey())));
})->in('Browser');
PHP
(cd app && DB_DATABASE=$pest_database vendor/bin/pest --colors=never --no-coverage tests/Browser) > pest.log 2>&1 || true
cp "$fixtures/app/tests/Pest.php" app/tests/Pest.php
# Pest leaves out the time of a case that takes none.
perl -ne 'print "passes: $1\n" if /^ *✓ (.*?\S)(?: +[\d.]+s)? *$/; print "fails: $1\n" if /^ *⨯ (.*?\S)(?: +[\d.]+s)? *$/' pest.log | sort > pest.txt
[[ $(grep -c '^passes' pest.txt) -ge 24 && $(grep -c '^fails' pest.txt) -ge 14 ]] || { cat pest.log; exit 1; }

echo '2. Both applications, on both engines, with one file'
compare playwright
LARAVEL_TEST_BROWSER_ENGINE=direct compare direct
for side in php rust; do
    grep -Fq "its output is in $home/run-$side.log" "$work/direct.log" || die "$(cat "$work/direct.log")"
done
php -r '
    $report = json_decode(file_get_contents($argv[1]), true, flags: JSON_THROW_ON_ERROR);
    foreach (["php", "rust"] as $side) {
        $paths = $report["runs"][$side] ?? [];
        $log = "$argv[2]/run-$side.log";
        $results = "$argv[2]/results-$side.jsonl";
        if ($paths !== ["log" => $log, "results" => $results] || !is_readable($log) || !is_readable($results)) {
            throw new RuntimeException("Missing run evidence for $side");
        }
    }
' "$work/direct.json" "$home"
files() { php -r 'echo json_encode(json_decode(file_get_contents($argv[1]))->files, JSON_PRETTY_PRINT);' "$1"; }
[[ $(files playwright.json) == "$(files direct.json)" ]] || die 'The engines ran different files'
same playwright.txt direct.txt 'The engines differ'
grep -q "^didn't run\|^only " playwright.txt && die "$(cat playwright.log)"
# No case that Pest fails passes here, and no other fails.
{ grep "^passes" playwright.txt | sed 's/^passes on both/passes/'; grep '^fails' playwright.txt | sed 's/^fails on both/fails/'; } | sort > ours.txt
[[ -z $(comm -13 pest.txt ours.txt) ]] || die "Pest says otherwise of: $(comm -13 pest.txt ours.txt)"
[[ $(grep -c '^passes' ours.txt) == 24 && $(grep -c '^fails' ours.txt) == 15 && $(grep -c "^can't" playwright.txt) == 8 ]] || die "$(cat playwright.txt)"
# The port does not hear what the observer of Invoice does: its case says so, and the models of the application in PHP do it.
grep -q 'needs_php.*Invoice runs PHP on created' "$home/results-rust.jsonl" || die "$(cat "$home/results-rust.jsonl")"
grep -q '"case":"[^"]*_numbers_an_invoice_with_a_service","status":"passed"' "$home/results-php.jsonl" || die "$(cat "$home/results-php.jsonl")"
if grep '{closure' "$home/rust/app.rs"; then die "A method of Eloquent was taken for a relation of the model"; fi

# The reported Pest name reruns the same failed case, alone on each side.
compare one tests/Browser/MistakesTest.php --case 'it expects another text'
grep -Fxq 'fails on both: it expects another text' "$work/one.txt"
[[ $(wc -l < "$work/one.txt") -eq 1 ]] || die 'The exact case selected other tests'
for side in php rust; do
    [[ $(wc -l < "$home/results-$side.jsonl") -eq 1 ]] || die "Another case ran on $side"
done
if browser compare --case 'expects another text' > "$work/unknown-case.log" 2>&1; then
    die 'A partial browser case name was accepted'
fi
grep -Fq 'No browser case named' "$work/unknown-case.log"

echo '3. The rows that Rust writes for the application in PHP'
# The check itself: without rows, and with another value than the one that the tests give.
mkdir -p check/none check/one check/other check/wrong
echo '{"projects": [{"name": "Rocket"}], "tags": [{"name": "quia"}]}' > check/one/a.json
echo '{"projects": [{"name": "Rocket"}], "tags": [{"name": "sunt"}]}' > check/other/a.json
echo '{"projects": [{"name": "Rocket-incorrect"}], "tags": [{"name": "quia"}]}' > check/wrong/a.json
rows_of() { php "$fixtures/checks/rows.php" compare "check/$1" "check/$2" > /dev/null 2>&1; }
rows_of one other || die 'A random name that differs is no difference'
if rows_of one wrong; then die 'The name that a test gives was taken for a random one'; fi
if rows_of none one || rows_of one none; then die 'Cases without rows passed'; fi
browser php > php.log 2>&1 || true
case $driver in sqlite) lane=$home/1.sqlite ;; *) lane=$(template_of "$work")_1 ;; esac
one() { (cd "$home/php" && CARGO_TARGET_DIR=$home/target cargo test --quiet --test suite -- --exact "$1") > one.log 2>&1; }
for test in $(php -r 'foreach (file($argv[1]) as $line) { $row = json_decode($line); if ($row->status === "passed") echo $row->case, "\n"; }' "$home/results-php.jsonl"); do
    one "$test" || { cat one.log; exit 1; }
    (cd app && DB_DATABASE=$lane php "$fixtures/checks/rows.php" dump "$work/app" "$work/rows/rust/${test##*__pest_}.json")
done
for file in rows/rust/*.json; do mv "$file" "$(sed -E 's#rows/rust/[0-9]+_#rows/rust/#' <<< "$file")"; done
php "$fixtures/checks/rows.php" compare rows/php rows/rust

echo '4. Differences planted in the application in Rust'
# planted NAME FILE FROM TO CASES...: only those cases tell the two applications apart.
planted() {
    local name=$1 file=$2 from=$3 to=$4; shift 4
    grep -qF -- "$from" "api/$file" || die "$file doesn't have: $from"
    FROM=$from TO=$to php -r 'file_put_contents($argv[1], str_replace(getenv("FROM"), getenv("TO"), file_get_contents($argv[1])));' "api/$file"
    compare "$name" tests/Browser/ProjectTest.php
    cp "$fixtures/api/$file" "api/$file"
    printf 'only PHP passes: %s\n' "$@" | sort > expected.txt
    grep '^only' "$name.txt" > found.txt || true
    same expected.txt found.txt "$name wasn't found in its cases"
    [[ $(grep -c '^passes on both' "$name.txt") == $((9 - $#)) ]] || die "$(cat "$name.log")"
}
planted text resources/views/me.html 'Hello' 'Hi' 'it signs a user in'
planted observer src/models/project.rs 'self.reference = format!("PRJ-{}", self.name.to_string().to_ascii_uppercase());' '' 'it sees a change made after the visit' 'it renames with the effects of the observer'
planted status src/lib.rs '.status(Status::Active)' '.status(Status::Done)' 'it renames with the effects of the observer'

echo '5. An application in PHP that changed'
browser php tests/Browser/ProjectTest.php > /dev/null
case_id=$(php -r 'echo json_decode(file($argv[1])[0])->case;' "$home/results-php.jsonl")
one "$case_id" || { cat one.log; exit 1; }
migration=$(cd app && ls database/migrations/*_desk_tables.php | head -1)
for file in app/Models/Task.php app/Models/Workspace.php app/Observers/ProjectObserver.php app/Enums/Status.php database/factories/TaskFactory.php "$migration"; do
    cp "app/$file" kept.php
    echo '// changed' >> "app/$file"
    # The tests alone, without the command that writes the models again.
    if one "$case_id"; then die "Old models ran after a change of $file"; fi
    grep -qF "changed after its models were written in Rust ($file" one.log || { cat one.log; exit 1; }
    cp kept.php "app/$file"
    one "$case_id" || { cat one.log; exit 1; }
done
if [[ $driver != sqlite ]]; then
    # Another copy of the project on the same server, with a column more, writes its models: these tests keep theirs.
    mkdir -p other no-cargo
    cp -R app api translated laravel-testing.toml other/
    cat > other/app/database/migrations/2099_01_01_000000_add_region.php <<'PHP'
<?php

return new class extends Illuminate\Database\Migrations\Migration
{
    public function up(): void
    {
        Illuminate\Support\Facades\Schema::table('workspaces', fn ($table) => $table->string('region'));
    }
};
PHP
    printf '#!/bin/sh\nexit 1\n' > no-cargo/cargo && chmod +x no-cargo/cargo
    if (cd other && PATH=$work/no-cargo:$PATH browser php) > other.log 2>&1; then die 'The tests of the other copy ran without cargo'; fi
    grep -q '^Writing the models' other.log || die "$(cat other.log)"
    one "$case_id" || { cat one.log; exit 1; }
fi
mkdir -p app/tests/Changed
cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
it('takes the estimate of the factory', function () {
    $task = App\Models\Task::factory()->create();

    visit("/projects/{$task->project_id}")->assertSeeIn("#task-{$task->id} .estimate", '9.75');
});
PHP
perl -pi -e 's/^crate = "api"/crate = "api"\ntests = ["tests\/Changed"]/' laravel-testing.toml
if browser php > changed.log 2>&1; then die 'The factory gave a value that it does not have'; fi
perl -pi -e "s/'1.50'/'9.75'/" app/database/factories/TaskFactory.php
browser php > changed.log 2>&1 || { cat changed.log; exit 1; }
grep -q '^Writing the models of the application in PHP again: .*TaskFactory.php' changed.log || die "$(cat changed.log)"
cp "$fixtures/app/database/factories/TaskFactory.php" app/database/factories/
# Whom a notification reached is a class and a key: an address may be that of no model, or go to another one later.
mkdir -p app/app/Notifications
cat > app/app/Notifications/Noticed.php <<'PHP'
<?php

namespace App\Notifications;

class Noticed extends \Illuminate\Notifications\Notification
{
    public function via(object $notifiable): array
    {
        return ['mail'];
    }
}
PHP
cat >> app/routes/web.php <<'PHP'
Route::get('/notice/{user}', function (App\Models\User $user) {
    Illuminate\Support\Facades\Notification::send($user, new App\Notifications\Noticed);

    return 'Sent';
});
Route::get('/notice-by-address/{user}', function (App\Models\User $user) {
    Illuminate\Support\Facades\Notification::route('mail', $user->email)->notify(new App\Notifications\Noticed);

    return 'Sent';
});
PHP
cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
use App\Models\User;
use App\Notifications\Noticed;
use Illuminate\Support\Facades\Notification;

it('tells a user from the next one with its address', function () {
    Notification::fake();
    $user = User::factory()->create(['email' => 'ada@example.com']);
    visit("/notice/{$user->id}")->assertSee('Sent');
    $user->update(['email' => 'ada@example.org']);
    $next = User::factory()->create(['email' => 'ada@example.com']);

    Notification::assertSentTo($user, Noticed::class);
    Notification::assertNotSentTo($next, Noticed::class);
    Notification::assertNothingSentTo($next);
});

it('tells a user from its address', function () {
    Notification::fake();
    $user = User::factory()->create();
    visit("/notice-by-address/{$user->id}")->assertSee('Sent');

    Notification::assertCount(1);
    Notification::assertNotSentTo($user, Noticed::class);
});
PHP
# The evaluator answers for a fake only when the process of the case serves the pages.
LARAVEL_TEST_BROWSER_SERVER=case browser php > notices.log 2>&1 || { cat notices.log; exit 1; }
cp "$fixtures/app/routes/web.php" app/routes/
cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
it('has the routes of the project again', function () {
    $task = App\Models\Task::factory()->create();

    visit("/projects/{$task->project_id}")->assertSeeIn("#task-{$task->id} .estimate", '1.50');
});
PHP
# A cached configuration names its own database, which may be the one of development.
rm -f "$home/inputs.version"
(cd app && php artisan config:cache --quiet)
if browser php > cached.log 2>&1; then die 'The models were written with a cached configuration'; fi
grep -q 'Use an uncached testing checkout' cached.log || die "$(cat cached.log)"
(cd app && php artisan config:clear --quiet)
if [[ $driver == pgsql ]]; then
    # The rows of `[browser] database`: what goes back is no change.
    source=laravel_testing_source_$$_$RANDOM
    databases "create database $source"
    made="$made $source"
    (cd app && DB_DATABASE=$source php artisan migrate --force --quiet)
    perl -pi -e "s/^crate = \"api\"/crate = \"api\"\ndatabase = \"$source\"/" laravel-testing.toml
    on_source() { (cd app && DB_DATABASE=$source php artisan tinker --execute "DB::unprepared(\"$1\")" > /dev/null); }
    is_written_again() { browser php > source.log 2>&1 || true; grep -q '^Writing the models' source.log; }
    is_written_again || die "$(cat source.log)"
    on_source "BEGIN; INSERT INTO tags (name) VALUES ('back'); ROLLBACK"
    if is_written_again; then die 'Rows that went back wrote the models again'; fi
    on_source "INSERT INTO tags (name) VALUES ('stays')"
    is_written_again || die 'A new row of the database did not write the models again'
    if is_written_again; then die 'The same rows wrote the models again'; fi
    # What goes back between two cases, and what needs a new copy. The template has the rows of that database.
    lane=laravel_testing_back_$$_$RANDOM
    made="$made $lane"
    goes_back "$(template_of "$work")" "$lane"
    perl -ni -e "print unless /^database = \"$source\"/" laravel-testing.toml
    browser php > again.log 2>&1 || { cat again.log; exit 1; }
    if grep -q laravel_test "$home/facts/schema.sql"; then die 'The schema of the application has that of its tests'; fi
elif [[ $driver != sqlite ]]; then
    # A lane is emptied between two cases, or made again: with generated columns, a routine, views and triggers,
    # and after a case that leaves another schema.
    cat > app/database/migrations/2026_02_01_000000_create_rates_table.php <<'PHP'
<?php

return new class extends Illuminate\Database\Migrations\Migration
{
    public function up(): void
    {
        Illuminate\Support\Facades\DB::unprepared('create table rates (id bigint unsigned auto_increment primary key, doubled int as (cents * 2) stored, cents int not null, tripled int as (cents * 3) virtual)');
        Illuminate\Support\Facades\DB::table('rates')->insert([['cents' => 5], ['cents' => 7], ['cents' => 9]]);
        Illuminate\Support\Facades\DB::table('rates')->where('id', 3)->delete();
        foreach ([
            'create table rated (cents int)',
            // In the mode of another session this || joins two texts.
            'create function in_all(cents int) returns int deterministic return cents * (1 || 1)',
            // The first one by its name is of the other.
            'create view one_total as select sum(cents) as cents from rates',
            "create view all_total as select in_all(cents) as cents, 'año' as per from one_total",
            'create trigger dearer before insert on rates for each row set new.cents = new.cents + 1',
            "create trigger rated after insert on rates for each row begin insert into rated values (new.cents); insert into rated values (0); end",
            'create trigger loud before insert on tags for each row set new.name = upper(new.name)',
        ] as $sql) Illuminate\Support\Facades\DB::unprepared($sql);
    }
};
PHP
    cat >> app/routes/web.php <<'PHP'
Route::get('/rates/{change}', function (string $change) {
    $count = fn (string $of, string $schema, string $more = '') => DB::scalar("select count(*) from information_schema.$of where $schema = database() $more");
    $state = json_encode([
        DB::table('rates')->orderBy('id')->get()->map(fn ($row) => "$row->id:$row->cents:$row->doubled:$row->tripled")->join(' '),
        DB::table('tags')->count(), $count('tables', 'table_schema', "and table_type = 'BASE TABLE' and table_name = 'kept'"), $count('views', 'table_schema'), $count('triggers', 'trigger_schema'),
        $count('routines', 'routine_schema'), DB::table('rated')->count(), DB::table('all_total')->value('cents'), DB::table('all_total')->value('per') === 'año',
        $count('statistics', 'table_schema', "and table_name = 'tags'"), $count('columns', 'table_schema', "and table_name = 'rates'"),
    ]);
    DB::unprepared([
        'row' => "insert into rates (cents) values (9); insert into tags (name) values ('new')",
        'gone' => 'delete from tags; delete from rates where id > 2',
        'update' => 'update rates set cents = 8 where id = 1',
        'delete' => 'delete from rates',
        'table' => 'create table kept (id int)',
        'view' => 'create view kept as select * from tags',
        'other-view' => 'alter view one_total as select 1 as cents',
        'trigger' => 'create trigger kept before insert on tags for each row set new.name = lower(new.name)',
        'no-trigger' => 'drop trigger dearer',
        'no-routine' => 'drop function in_all',
        'index' => 'create index kept on tags (created_at)',
        'column' => 'alter table rates drop column tripled',
        'mark' => 'create event kept on schedule every 1 year starts current_timestamp + interval 1 year do do 0',
        'none' => 'do 0',
    ][$change]);

    return "<h1>rates</h1><p id=state>$state</p><p id=next>".($change === 'row' ? json_encode([$count('events', 'event_schema'), DB::table('rates')->max('id'), DB::table('all_total')->value('cents'), DB::table('rated')->pluck('cents'), DB::table('tags')->value('name'), DB::table('tags')->value('id')]) : '').'</p>';
});
PHP
    cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
it('starts as the template', function (string $change) {
    visit("/rates/$change")->assertSeeIn('#state', '["1:5:10:15 2:7:14:21",0,0,2,3,1,0,12,true,2,4]');
})->with(['none', 'row', 'row', 'update', 'delete', 'table', 'view', 'other-view', 'trigger', 'no-trigger', 'no-routine', 'index', 'column', 'row']);

// Nobody looks for an event: it tells the same lane from another one.
it('gives the next id of the template in the same lane, and has its triggers', function (int $marks, string $change) {
    visit('/rates/row')->assertSeeIn('#next', "[$marks,4,22,[10,0],\"NEW\",1]");
    visit("/rates/$change")->assertSee('rates');
})->with([[0, 'column'], [0, 'mark'], [1, 'gone'], [1, 'none']]);
PHP
    # One lane for all.
    browser php --workers 1 > lanes.log 2>&1 || { cat lanes.log; exit 1; }
    cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
it('has the trigger', function () {
    expect(App\Models\Tag::factory()->create(['name' => 'quiet'])->refresh()->name)->toBe('QUIET');
    visit('/')->assertSee('0 projects');
});
PHP
    compare triggers
    [[ $(grep -c '^passes on both' triggers.txt) == 1 ]] || die "$(cat triggers.log)"
    cat > app/database/migrations/2026_02_02_000000_name_the_database.php <<'PHP'
<?php

return new class extends Illuminate\Database\Migrations\Migration
{
    public function up(): void
    {
        $database = Illuminate\Support\Facades\DB::getDatabaseName();
        Illuminate\Support\Facades\DB::unprepared("create trigger tied before delete on tags for each row insert into `$database`.rated values (1)");
    }
};
PHP
    if browser php > tied.log 2>&1; then die 'A trigger that writes in another database was copied'; fi
    grep -q "can't have the trigger tied of the application: it names its database" tied.log || die "$(cat tied.log)"
    rm app/database/migrations/2026_02_0*.php
    cp "$fixtures/app/routes/web.php" app/routes/
fi

echo '6. A server that does not start, and 8 cases at once'
rm -rf app/tests/Changed && mkdir -p app/tests/Many bin
perl -pi -e 's/tests\/Changed/tests\/Many/' laravel-testing.toml
php -r '
echo "<?php\nuse App\\Models\\{Project, Tag, Task, User, Workspace};\n";
for ($i = 0; $i < 48; $i++) { $n = $i % 4 + 1; $more = $n + 1; echo <<<PHP

    it("has only its rows $i", function () {
        expect(Project::withTrashed()->count())->toBe(0)->and(User::count())->toBe(0)->and(Tag::count())->toBe(0);
        \$project = Project::factory()->has(Task::factory()->count($n))->create(["name" => "Mine $i"]);
        \$project->tags()->attach(Tag::factory()->create(["name" => "same"]));

        visit("/")->assertSeeIn("#total", "1 projects")->assertSee("Mine $i")->assertSee("$n tasks")->click("Mine $i")->fill("title", "More")->press("Add")->assertSee("More");

        expect(Task::count())->toBe($more)->and(Workspace::count())->toBe(1)->and(User::count())->toBe(1);
    });

    PHP; }' > app/tests/Many/ManyTest.php
for round in $(seq "${ROUNDS:-3}"); do
    compare "many$round"
    [[ $(grep -c '^passes on both' "many$round.txt") == 48 ]] || { cat "many$round.log"; exit 1; }
done
printf '#!/bin/sh\ncase "$*" in *browser-server.php*) echo no server >&2; exit 1;; esac\nexec "%s" "$@"\n' "$(command -v php)" > bin/php
chmod +x bin/php
PATH=$work/bin:$PATH compare lost
[[ $(grep -c "^didn't run" lost.txt) == 48 ]] || die "Without a server: $(cat lost.log)"
echo "Verified the browser cases with their data in Rust against both applications on $driver"
