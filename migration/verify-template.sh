#!/usr/bin/env bash
# Run a Pest suite with [template] on PostgreSQL and count its migrations: a worker uses its copy of
# the template while no case has changed it, and Laravel migrates whenever that is not the same.
# Usage: PATH="/path/to/postgresql/bin:$PATH" bash migration/verify-template.sh
# It needs initdb and pg_ctl, PHP 8.4 or later with pdo_pgsql, Composer, cargo and rustfmt. The
# PostgreSQL server is its own and goes with it. KEEP=1 keeps the folder.
set -euo pipefail
cd "$(dirname "$0")/.."
work=$(mktemp -d)
cleanup() {
    if [[ -f $work/pg/postmaster.pid ]]; then pg_ctl -D "$work/pg" -m immediate stop >/dev/null || true; fi
    if [[ "${KEEP:-0}" == 1 ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi
}
trap cleanup EXIT
port=$(php -r '$s=stream_socket_server("tcp://127.0.0.1:0"); echo substr(strrchr(stream_socket_get_name($s,false),":"),1);')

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
initdb -U suite -D "$work/pg" -A trust --no-locale -E UTF8 >/dev/null
pg_ctl -D "$work/pg" -l "$work/pg.log" -o "-h 127.0.0.1 -k '' -p $port" -w start >/dev/null || { cat "$work/pg.log"; exit 1; }
cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
wait "$skeleton"

cd "$work"
mkdir translated
cat >> app/.env <<ENV

DB_CONNECTION=pgsql
DB_HOST=127.0.0.1
DB_PORT=$port
DB_USERNAME=suite
DB_PASSWORD=
ENV
cp app/.env app/.env.testing
# A second database, and a connection that does not throw its errors.
mv app/config/database.php app/database-config.php
cat > app/config/database.php <<'PHP'
<?php

$config = require __DIR__.'/../database-config.php';
$config['connections']['pgsql']['options'] = env('PDO_SILENT') ? [PDO::ATTR_ERRMODE => PDO::ERRMODE_SILENT] : [];
$config['connections'] += env('BROKEN') ? ['broken' => ['driver' => 'pgsql', 'url' => 'pgsql:///#']] : [];
$config['connections']['other'] = ['database' => 'other_testing', 'url' => env('OTHER_URL')] + $config['connections']['pgsql'];

return $config;
PHP
cat > app/database/migrations/2030_01_01_000001_use_the_server.php <<'PHP'
<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Schema;

return new class extends Migration
{
    public function up(): void
    {
        if (getenv('OTHER_DATABASE')) {
            Schema::connection('other')->dropIfExists('logs');
            Schema::connection('other')->create('logs', fn ($table) => $table->id());
        }
        // Only a role that skips the policies can read the whole table.
        if (getenv('PDO_SILENT')) {
            DB::statement('alter table jobs enable row level security');
            DB::statement('alter table jobs force row level security');
        }
    }
};
PHP
mkdir app/first-migrations app/last-migrations app/more-migrations
cat > app/app/Providers/AppServiceProvider.php <<'PHP'
<?php

namespace App\Providers;

use Illuminate\Support\Facades\DB;
use Illuminate\Support\ServiceProvider;

class AppServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        $this->loadMigrationsFrom([base_path('first-migrations'), base_path('last-migrations')]);
        // What the database held when the application booted.
        if (getenv('READS_DATABASE')) {
            config(['app.booted_with' => rescue(fn () => DB::table('users')->pluck('name')->all(), 'nothing', false)]);
        }
    }
}
PHP
# Each process has a temporary directory of its own.
echo "<?php return ['directory' => sys_get_temp_dir()];" > app/config/scratch.php
# Each run of the migrations leaves a line.
cat > app/database/migrations/2030_01_01_000000_count_the_runs.php <<'PHP'
<?php

use Illuminate\Database\Migrations\Migration;

return new class extends Migration
{
    public function up(): void
    {
        file_put_contents(getenv('MIGRATIONS_LOG'), "run\n", FILE_APPEND | LOCK_EX);
    }
};
PHP
cat > app/database/seeders/DatabaseSeeder.php <<'PHP'
<?php

namespace Database\Seeders;

use Illuminate\Database\Seeder;
use Illuminate\Support\Facades\DB;

class DatabaseSeeder extends Seeder
{
    public function run(): void
    {
        DB::table('users')->insert(['name' => 'Seeded', 'email' => 'seeded@example.org', 'password' => 'x']);
    }
}
PHP
cat > app/tests/SeededTestCase.php <<'PHP'
<?php

namespace Tests;

abstract class SeededTestCase extends TestCase
{
    protected $seed = true;
}
PHP
cat > app/tests/CustomTestCase.php <<'PHP'
<?php

namespace Tests;

use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;
use Illuminate\Support\Facades\DB;

abstract class CustomTestCase extends TestCase
{
    use RefreshDatabase;

    protected function refreshTestDatabase()
    {
        if (! RefreshDatabaseState::$migrated) {
            $this->artisan('migrate:fresh');
            DB::table('users')->insert(['name' => 'Custom', 'email' => 'custom@example.org', 'password' => 'x']);
            RefreshDatabaseState::$migrated = true;
        }

        $this->beginDatabaseTransaction();
    }
}
PHP
# What a test case changes before Laravel migrates. NAME: STATEMENT, after its application boots.
changes() {
    cat > "app/tests/$1TestCase.php" <<PHP
<?php

namespace Tests;

abstract class $1TestCase extends TestCase
{
    public function createApplication()
    {
        \$app = parent::createApplication();
        $2

        return \$app;
    }
}
PHP
}
changes Path "\$app['migrator']->path(\$app->basePath('more-migrations'));"
changes Reversed "(function () { \$this->paths = array_reverse(\$this->paths); })->call(\$app['migrator']);"
# As in a run with --tia-record, which records what each case runs.
changes Recorded "putenv('UNIT_TIA_DIR='.sys_get_temp_dir());"
changes Config "\$app['config']->set('app.name', 'Another');"
changes Listener "\$app['events']->listen(\\Illuminate\\Database\\Events\\SchemaLoaded::class, fn () => null);"
changes Connected "\$app['db']->select('select 1');"
cat > app/tests/BeforeTestCase.php <<'PHP'
<?php

namespace Tests;

use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabaseState;
use Illuminate\Support\Facades\DB;

abstract class BeforeTestCase extends TestCase
{
    use RefreshDatabase;

    // It commits a row that migrate:fresh drops, and leaves no connection that tells it.
    protected function beforeRefreshingDatabase()
    {
        if (RefreshDatabaseState::$migrated) {
            return;
        }
        DB::table('users')->insert(['name' => 'Before', 'email' => 'before@example.org', 'password' => 'x']);
        DB::purge();
    }
}
PHP
cat > app/tests/OwnArtisanTestCase.php <<'PHP'
<?php

namespace Tests;

abstract class OwnArtisanTestCase extends TestCase
{
    public function artisan($command, $parameters = []): int
    {
        return $this->realArtisan($command, $parameters);
    }
}
PHP
cat > app/tests/LateSeedTestCase.php <<'PHP'
<?php

namespace Tests;

abstract class LateSeedTestCase extends TestCase
{
    protected bool $seed;

    protected function setUp(): void
    {
        $this->seed = false;
        parent::setUp();
    }
}
PHP
cat > app/tests/CountsHooks.php <<'PHP'
<?php

namespace Tests;

trait CountsHooks
{
    private const int LIMIT = 3;

    private static int $hooks = 0;

    private function add(int &$count): void
    {
        ++$count;
    }
}
PHP
cat > app/tests/Pest.php <<'PHP'
<?php

use Illuminate\Foundation\Testing\LazilyRefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(Tests\TestCase::class, RefreshDatabase::class)->in('Feature/Plain', 'Feature/Ids', 'Feature/Mixed/SecondTest.php', 'Feature/Later', 'Feature/Twice/BTest.php', 'Feature/Twice/DTest.php', 'Feature/IdsAfter/SecondTest.php', 'Feature/Order/ThirdTest.php', 'Feature/Other', 'Feature/Direct');
uses(Tests\TestCase::class, LazilyRefreshDatabase::class)->in('Feature/Lazy', 'Feature/LazyAfter/SecondTest.php', 'Feature/Order/FirstTest.php');
uses(Tests\SeededTestCase::class, RefreshDatabase::class)->in('Feature/Seeded');
uses(Tests\CustomTestCase::class)->in('Feature/Custom');
uses(Tests\TestCase::class)->in('Feature/Boots');
uses(Tests\BeforeTestCase::class)->in('Feature/Before');
uses(Tests\TestCase::class)->in('Feature/Mixed/FirstTest.php', 'Feature/Twice/ATest.php', 'Feature/Twice/CTest.php', 'Feature/IdsAfter/FirstTest.php', 'Feature/LazyAfter/FirstTest.php', 'Feature/Order/SecondTest.php', 'Feature/Own');
uses(Tests\PathTestCase::class, RefreshDatabase::class)->in('Feature/Path');
uses(Tests\ReversedTestCase::class, RefreshDatabase::class)->in('Feature/Reversed');
uses(Tests\RecordedTestCase::class, RefreshDatabase::class)->in('Feature/Recorded');
uses(Tests\ConfigTestCase::class, RefreshDatabase::class)->in('Feature/Config');
uses(Tests\ListenerTestCase::class, RefreshDatabase::class)->in('Feature/Listener');
uses(Tests\ConnectedTestCase::class, RefreshDatabase::class)->in('Feature/Connected');
uses(Tests\OwnArtisanTestCase::class, RefreshDatabase::class)->in('Feature/OwnArtisan');
uses(Tests\TestCase::class, RefreshDatabase::class, Tests\CountsHooks::class)->beforeEach(function () {
    $count = 0;
    $this->add($count);
    expect($count)->toBe(1)->and(++self::$hooks)->toBeLessThan(self::LIMIT);
})->in('Feature/Hooks');
uses(Tests\LateSeedTestCase::class, RefreshDatabase::class)->in('Feature/LateSeed');
PHP
# counts FILE NAMES: two cases that find only the users NAMES and write one more.
counts() {
    mkdir -p "$(dirname "app/tests/Feature/$1")"
    cat > "app/tests/Feature/$1" <<PHP
<?php

use Illuminate\Support\Facades\DB;

it('finds only the users of its database', function (int \$row) {
    expect(DB::table('users')->pluck('name')->all())->toBe([$2]);
    DB::table('users')->insert(['name' => 'Left', 'email' => 'left@example.org', 'password' => 'x']);
    expect(DB::table('users')->count())->toBe(count([$2]) + 1);
})->with([1, 2]);
PHP
}
mkdir -p app/tests/Feature/Boots
cat > app/tests/Feature/Boots/BootsTest.php <<'PHP'
<?php

it('boots from the database of the template', function () {
    expect(config('app.booted_with'))->toBe(['Seeded']);
});
PHP
counts Plain/PlainTest.php ''
counts Lazy/LazyTest.php ''
counts Seeded/SeededTest.php "'Seeded'"
counts Custom/CustomTest.php "'Custom'"
counts Mixed/SecondTest.php ''
counts Later/LaterTest.php ''
counts Twice/BTest.php ''
counts Twice/DTest.php ''
counts LazyAfter/SecondTest.php ''
counts Order/ThirdTest.php ''
for name in Path Reversed Recorded Config Listener Before Connected OwnArtisan LateSeed Hooks; do counts "$name/${name}Test.php" ''; done
cat > app/tests/Feature/Order/FirstTest.php <<'PHP'
<?php

it('asks nothing of the database', function () {
    expect(true)->toBeTrue();
});
PHP
mkdir -p app/tests/Feature/Other
cat > app/tests/Feature/Other/OtherTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('commits a row in the second database', function (int $row) {
    expect(DB::connection('other')->table('logs')->count())->toBe(0);
    DB::connection('other')->table('logs')->insert(['id' => $row]);
    expect(DB::connection('other')->table('logs')->count())->toBe(1);
})->with([1, 2]);
PHP
mkdir -p app/tests/Feature/Direct
sed 's/\[1, 2\]/[1]/' app/tests/Feature/Other/OtherTest.php > app/tests/Feature/Direct/DirectTest.php
# Rows that roll back use up ids: the next process starts from the template's.
mkdir -p app/tests/Feature/Ids
cat > app/tests/Feature/Ids/IdsTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('starts the ids again', function (int $row) {
    expect(DB::table('users')->insertGetId(['name' => 'First', 'email' => 'first@example.org', 'password' => 'x']))->toBe(1);
})->with([1, 2, 3]);
PHP
mkdir -p app/tests/Feature/IdsAfter
cp app/tests/Feature/Ids/IdsTest.php app/tests/Feature/IdsAfter/SecondTest.php
# These cases have no transaction: their rows stay in the worker's database.
for file in Mixed/FirstTest Order/SecondTest Own/OwnTest Twice/ATest Twice/CTest IdsAfter/FirstTest LazyAfter/FirstTest; do
    mkdir -p "app/tests/Feature/$(dirname $file)"
    cat > "app/tests/Feature/$file.php" <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('commits a row', function () {
    usleep(300000);
    DB::table('users')->insert(['name' => 'Committed', 'email' => 'committed@example.org', 'password' => 'x']);
    expect(DB::table('users')->count())->toBeGreaterThan(0);
});
PHP
done
# By far the longest, also on a busy machine: the next run starts it first.
sed -i.bak 's/usleep(300000)/usleep(2000000)/' app/tests/Feature/Own/OwnTest.php
rm app/tests/Feature/Own/OwnTest.php.bak

config() {
    cat > "$1.toml" <<TOML
root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "$1_testing"
codegen = "llvm"
$3

[translate]
helpers = ["tests/Pest.php"]

[template]
$2

[[fresh]]
file = "tests/Feature/Own/OwnTest.php"

[env]
DB_CONNECTION = "pgsql"
MIGRATIONS_LOG = "$work/$1.migrations"
$4
TOML
}
config plain '' '' ''
config seeded 'seed = true' 'cached_boot = false' ''
# Without shared folders each case runs in a process of its own, forked from the pool.
config forked '' 'shared = []' ''
config boots 'seed = true' 'shared = []' 'READS_DATABASE = "1"'
config double '' 'shared = []
databases = ["double_testing", "123", "other_testing"]' 'OTHER_DATABASE = "1"'
# With cached_boot = false the second connection of a shared case names the suite's database itself.
config direct '' 'cached_boot = false
databases = ["direct_testing", "other_testing"]' 'OTHER_DATABASE = "1"'
# A connection that nobody can use.
config broken '' 'shared = []' 'BROKEN = "1"'
# The second connection's URL names the database for every case.
config linked '' 'shared = []
databases = ["linked_testing", "other_testing"]' "OTHER_DATABASE = \"1\"
OTHER_URL = \"pgsql://suite@127.0.0.1:$port/other_testing\""
# Its role is not a superuser, so it cannot compare the table with policies.
config silent '' 'shared = []' 'PDO_SILENT = "1"
DB_USERNAME = "limited"'
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'create role limited login createdb'
"$bin" laravel-test suite translate --config plain.toml | tee translate.log
grep -q ' 0 incomplete files' translate.log
"$bin" laravel-test suite contexts --config plain.toml

# expect CONFIG MIGRATIONS ARGUMENTS...: the run passes and migrates that many times.
expect() {
    local name=$1 count=$2 log="$work/$1.migrations" ran
    shift 2
    : > "$log"
    "$bin" laravel-test suite test --config "$name.toml" "$@" > run.log 2>&1 || { cat run.log; exit 1; }
    ran=$(wc -l < "$log")
    if [[ $ran -ne $count ]]; then cat run.log; echo "$name $*: $ran migrations instead of $count"; exit 1; fi
}
expect plain 1 --workers 2 tests/Feature/Plain # The template.
expect plain 0 --workers 2 tests/Feature/Plain
expect plain 0 --workers 1 tests/Feature/Lazy
echo 'Verified that cases use the copy of the template without migrating it again'
# What the template does not hold.
expect plain 1 --workers 1 tests/Feature/Seeded
expect plain 1 --workers 1 tests/Feature/Custom
expect seeded 2 --workers 1 tests/Feature/Plain
expect seeded 0 --workers 1 tests/Feature/Seeded
for name in Path Reversed Recorded Config Listener Before OwnArtisan Hooks; do expect plain 1 --workers 1 "tests/Feature/$name"; done
sed -i.bak 's|<env name="APP_ENV"|<env name="BUILT_WITH" value="1"/><env name="APP_ENV"|' app/phpunit.xml
expect plain 1 --workers 1 tests/Feature/Plain # The template.
# Another role builds it again, though only the shell names it.
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'create role second superuser login'
DB_USERNAME=second expect plain 1 --workers 1 tests/Feature/Plain # The template.
DB_USERNAME=second expect plain 0 --workers 1 tests/Feature/Plain
expect plain 1 --workers 1 tests/Feature/Plain # The template.
# And so does another value of the shell for a name of .env.testing, as Laravel reads it.
printf '\xef\xbb\xbf"BUILT_FOR"=one\nSCRATCH=${TMPDIR}/scratch\n' | cat - app/.env > app/.env.testing
expect plain 1 --workers 1 tests/Feature/Plain # The file changed.
expect plain 0 --workers 1 tests/Feature/Plain # Not the temporary directory of the run.
BUILT_FOR=two expect plain 1 --workers 1 tests/Feature/Plain
# Also for one that only .env names, though Laravel does not load it.
echo 'ONLY_HERE=one' >> app/.env
expect plain 1 --workers 1 tests/Feature/Plain # The file changed.
ONLY_HERE=two expect plain 1 --workers 1 tests/Feature/Plain
expect plain 1 --workers 1 tests/Feature/Plain
ONLY_HERE= expect plain 1 --workers 1 tests/Feature/Plain # Empty is a value too.
# A named pipe that nobody writes to: reading it would not end.
mv app/.env app/.env.file
mkfifo app/.env
expect plain 1 --workers 1 tests/Feature/Plain
rm app/.env
mv app/.env.file app/.env
expect plain 1 --workers 1 tests/Feature/Plain
echo 'Verified that Laravel migrates when the test case builds another database'
# The pools boot meanwhile, and again after a build: the first time there is no database at all.
expect boots 1 --workers 1 tests/Feature/Boots # The template.
expect boots 0 --workers 1 tests/Feature/Boots
psql -h 127.0.0.1 -p "$port" -U suite -d boots_testing -qc "comment on database boots_testing is null; truncate users"
expect boots 1 --workers 1 tests/Feature/Boots # The template.
echo 'Verified that no pool keeps what it read before the template was built'
expect plain 0 --workers 2 tests/Feature/Plain tests/Feature/Connected
# A case that commits, in the same process and in one that ran before.
expect plain 1 --workers 1 tests/Feature/Mixed
expect plain 1 --workers 1 tests/Feature/Order
# The second run knows the durations, so the case that commits, the longest, goes first.
"$bin" laravel-test suite test --config plain.toml --workers 1 tests/Feature/Own tests/Feature/Later > run.log 2>&1 || { cat run.log; exit 1; }
expect plain 1 --workers 1 tests/Feature/Own tests/Feature/Later
[[ $(grep -m1 '^test result' run.log) == *' 1 passed'* ]] || { cat run.log; exit 1; }
echo 'Verified that the rows a case commits do not reach the next process or test case'
expect forked 1 --workers 1 tests/Feature/Plain # The template.
expect forked 0 --workers 1 tests/Feature/Plain tests/Feature/Ids tests/Feature/LateSeed
# The first case commits a row, and the database that Laravel migrates then is no longer the copy.
expect forked 1 --workers 1 tests/Feature/Mixed # The second case. The third finds what that one left.
expect forked 2 --workers 1 tests/Feature/Twice # What Laravel migrated is not kept after another row.
expect forked 1 --workers 1 tests/Feature/IdsAfter
# A case that migrates at its first query can have changed the clock: no other case uses its database.
expect forked 2 --workers 1 tests/Feature/LazyAfter
expect double 2 --workers 1 tests/Feature/Other # The template and the second case.
expect direct 2 --workers 1 tests/Feature/Direct # The template and the case.
expect direct 1 --workers 1 tests/Feature/Direct # The row is not in the copies, which are the same.
expect linked 2 --workers 1 tests/Feature/Direct
expect linked 1 --workers 1 tests/Feature/Direct
expect broken 3 --workers 1 tests/Feature/Plain # The template and both cases.
expect silent 3 --workers 1 tests/Feature/Plain # The same.
echo 'Verified that a later process uses the database again only when no case changed it'

# Every change that commits, on a copy of the seeded template.
cat > changes.php <<'PHP'
<?php
require $argv[1];
use PestRustUnit\TemplateState;
$connect = static fn (string $database) => new PDO("pgsql:host=127.0.0.1;port=$argv[2];dbname=$database", 'suite', '', [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
$server = $connect('postgres');
$template = $connect('seeded_testing');
$template->exec('create table if not exists notes (id serial primary key, body text)');
$template->exec("insert into notes (body) select 'note '||n from generate_series(1,500) n");
$template->exec('create materialized view if not exists totals as select count(*) from notes');
$template->exec('create or replace function one() returns int language sql as $$ select 1 $$');
$template->exec("select lo_from_bytea(4242, 'first')");
$template->exec('grant select on all tables in schema public to limited; grant select on all sequences in schema public to limited');
$state = json_decode(json_encode(TemplateState::capture($template)), true);
$limited = new PDO("pgsql:host=127.0.0.1;port=$argv[2];dbname=seeded_testing", 'limited', '', [PDO::ATTR_ERRMODE => PDO::ERRMODE_EXCEPTION]);
if (TemplateState::capture($limited) !== null) {
    echo "A role that cannot read the large objects compared them\n";
    exit(1);
}
$limited = null;
$template = null;
$user = "insert into users (name,email,password) values ('x','x@example.org','x')";
$same = [
    'nothing' => '', 'rows that roll back' => "begin; $user; update notes set body = 'x'; delete from notes; rollback",
    'schema that rolls back' => 'begin; create table t (id int); alter table notes add extra int; truncate notes; drop table users cascade; rollback',
    'ids' => "select nextval('users_id_seq'), nextval('notes_id_seq'); select setval('users_id_seq', 900)",
    'statistics' => 'analyze', 'a vacuum' => 'vacuum', 'a vacuum after a rollback' => ["begin; $user; delete from notes; rollback", 'vacuum'],
    'a temporary table' => 'create temporary table scratch (id int); insert into scratch values (1); drop table scratch',
];
$other = [
    'a row' => $user, 'an update' => "update notes set body = 'x' where id = 7", 'an update to the same value' => 'update notes set body = body where id = 7',
    'a deletion' => 'delete from notes where id = 7', 'the last row deleted' => 'delete from notes where id = 500',
    'a deletion and a row like it' => ['delete from notes where id = 500', "insert into notes values (500,'note 500')"],
    'the same after a vacuum' => ['delete from notes where id = 500', 'vacuum notes', "insert into notes values (500,'note 500')"],
    'an empty table truncated' => 'truncate sessions', 'a truncated table' => 'truncate notes', 'a table' => 'create table t (id int)', 'a dropped table' => 'drop table sessions',
    'a column' => 'alter table notes add extra int', 'a dropped column' => 'alter table notes drop body', 'a default' => "alter table notes alter body set default 'x'",
    'an index' => 'create index on notes (body)', 'a constraint' => 'alter table notes add check (id > 0)', 'a view' => 'create view v as select 1', 'a type' => "create type mood as enum ('ok')",
    'a function' => 'create or replace function one() returns int language sql as $$ select 2 $$', 'a schema' => 'create schema s',
    'a trigger' => 'create trigger t before update on notes for each row execute function suppress_redundant_updates_trigger()',
    'a large object' => "select lo_from_bytea(4243, 'second')", 'the contents of a large object' => "select lo_put(4242, 0, 'other')",
    'a collation' => 'create collation c (locale = \'C\')', 'default privileges' => 'alter default privileges grant select on tables to limited',
    'a refreshed view' => 'refresh materialized view totals', 'a sequence' => 'create sequence s', 'a dropped sequence' => 'drop sequence notes_id_seq cascade',
];
$sequences = static fn (PDO $pdo) => json_encode($pdo->query('select (select row(last_value,is_called) from users_id_seq), (select row(last_value,is_called) from notes_id_seq), (select row(last_value,is_called) from jobs_id_seq)')->fetch(PDO::FETCH_NUM));
$first = null;
$failed = 0;
foreach ([[$same, true], [$other, false]] as [$changes, $expected]) {
    foreach ($changes as $name => $statements) {
        $server->exec('drop database if exists changes_test');
        $server->exec('create database changes_test template seeded_testing strategy file_copy');
        $pdo = $connect('changes_test');
        $first ??= $sequences($pdo);
        foreach (array_filter((array) $statements) as $statement) $pdo->exec($statement);
        $pdo = null;
        $pdo = $connect('changes_test');
        try { $kept = TemplateState::restore($pdo, $state); } catch (PDOException) { $kept = false; }
        if ($kept !== $expected || $kept && $sequences($pdo) !== $first) { echo "Wrong answer after $name\n"; ++$failed; }
        $pdo = null;
    }
}
// A session that has not ended its transaction may still commit it.
$server->exec('drop database if exists changes_test');
$server->exec('create database changes_test template seeded_testing strategy file_copy');
$open = $connect('changes_test');
$open->exec("begin; $user");
if (TemplateState::restore($connect('changes_test'), $state)) { echo "Wrong answer with an open transaction\n"; ++$failed; }
exit($failed ? 1 : 0);
PHP
php changes.php "$OLDPWD/migration/runner/template.php" "$port"
echo 'Verified that every committed change is found, and that what rolls back is not one'
