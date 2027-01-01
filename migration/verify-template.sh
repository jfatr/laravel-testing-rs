#!/usr/bin/env bash
# Run a Pest suite with [template] on PostgreSQL and SQLite and count its migrations: a worker uses its copy of
# the template, or a new one after a case changed it, and Laravel migrates whenever that is not the same.
# Usage: PATH="/path/to/postgresql/bin:$PATH" bash migration/verify-template.sh
# It needs initdb and pg_ctl, PHP 8.4 or later with pdo_pgsql and pdo_sqlite, Composer, cargo and rustfmt. The
# PostgreSQL server is its own and goes with it. KEEP=1 keeps the folder.
set -euo pipefail
cd "$(dirname "$0")/.."
migration="$PWD/migration"
probe="$migration/fixtures/template.php"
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
pg_ctl -D "$work/pg" -l "$work/pg.log" -o "-h 127.0.0.1 -k '' -p $port -c max_prepared_transactions=2" -w start >/dev/null || { cat "$work/pg.log"; exit 1; }
cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
wait "$skeleton"
DB_HOST=127.0.0.1 DB_PORT="$port" DB_USERNAME=suite php migration/verify-hook-lock.php "$work/app/vendor/autoload.php" pgsql postgres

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
if (env('PERSISTENT')) $config['connections']['sqlite']['options'] = [PDO::ATTR_PERSISTENT => true];
$config['connections']['pgsql']['options'] = env('PDO_SILENT') ? [PDO::ATTR_ERRMODE => PDO::ERRMODE_SILENT] : [];
$config['connections'] += env('BROKEN') ? ['broken' => ['driver' => 'pgsql', 'url' => 'pgsql:///#']] : [];
$config['connections']['other'] = ['database' => 'other_testing', 'url' => env('OTHER_URL')] + $config['connections'][env('DB_CONNECTION')];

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

use Illuminate\Support\Facades\Schema;
use Illuminate\Support\ServiceProvider;

class AppServiceProvider extends ServiceProvider
{
    public static function prepended(): bool
    {
        return defined('PREPENDED') && PREPENDED && (new \ReflectionFunction('uniqid'))->isUserDefined();
    }

    public function boot(): void
    {
        if ($log = getenv('TASK_LOG')) {
            $this->app['events']->listen(\Laravel\Octane\Events\TaskTerminated::class, static function ($event) use ($log) {
                // Octane reads the worker's config after Laravel has torn down the test.
                (new \Laravel\Octane\Listeners\CollectGarbage)->handle($event);
                file_put_contents($log, "terminated\n", FILE_APPEND | LOCK_EX);
            });
        }
        // A configuration that the application keeps in the database.
        if (getenv('READS_DATABASE')) {
            config(['app.migrated' => rescue(fn () => Schema::hasTable('users'), false, false)]);
        }
        $this->loadMigrationsFrom([base_path('first-migrations'), base_path('last-migrations')]);
    }
}
PHP
# Each process has a temporary directory of its own.
echo "<?php return ['directory' => sys_get_temp_dir(), 'truncated' => env('PERSISTENT') ? 0 : 1];" > app/config/scratch.php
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
        static $counter = 0;
        DB::table('users')->insert(['name' => ++$counter === 1 ? 'Seeded' : 'Repeated', 'email' => 'seeded@example.org', 'password' => 'x']);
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
changes Listener "\$app['events']->listen(\\Illuminate\\Database\\Events\\MigrationsEnded::class, fn () => null);"
changes Connected "\$app['db']->select('select 1');"
# A package that listens to an event that Laravel sends only when it loads a schema file.
changes Schema "\$app['events']->listen(\\Illuminate\\Database\\Events\\SchemaLoaded::class, fn () => null);"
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
uses(Tests\BeforeTestCase::class)->in('Feature/Before');
uses(Tests\TestCase::class)->afterEach(function () {
    if (!getenv('LOCK_COPY')) return;
    // Keep a separate session alive after the case commits, through the next refresh.
    $port = config('database.connections.pgsql.port');
    $holder = new PDO("pgsql:host=127.0.0.1;port=$port;dbname=postgres",'suite');
    $copy = Illuminate\Support\Facades\DB::connection()->getDatabaseName();
    $holder->query("select pg_advisory_lock(hashtextextended('laravel-testing/$copy',0))")->fetchColumn();
    $GLOBALS['replacementLock'] = $holder;
})->in('Feature/Mixed/FirstTest.php');
uses(Tests\TestCase::class)->in('Feature/Twice/ATest.php', 'Feature/Twice/CTest.php', 'Feature/IdsAfter/FirstTest.php', 'Feature/LazyAfter/FirstTest.php', 'Feature/ConnectedAfter/FirstTest.php', 'Feature/Order/SecondTest.php', 'Feature/Own');
uses(Tests\PathTestCase::class, RefreshDatabase::class)->in('Feature/Path');
uses(Tests\ReversedTestCase::class, RefreshDatabase::class)->in('Feature/Reversed');
uses(Tests\RecordedTestCase::class, RefreshDatabase::class)->in('Feature/Recorded');
uses(Tests\ConfigTestCase::class, RefreshDatabase::class)->in('Feature/Config');
uses(Tests\ListenerTestCase::class, RefreshDatabase::class)->in('Feature/Listener');
uses(Tests\ConnectedTestCase::class, RefreshDatabase::class)->in('Feature/Connected', 'Feature/ConnectedAfter/SecondTest.php');
uses(Tests\SchemaTestCase::class, RefreshDatabase::class)->in('Feature/Schema');
uses(Tests\OwnArtisanTestCase::class, RefreshDatabase::class)->in('Feature/OwnArtisan');
uses(Tests\TestCase::class, RefreshDatabase::class, Tests\CountsHooks::class)->beforeEach(function () {
    $count = 0;
    $this->add($count);
    expect($count)->toBe(1)->and(++self::$hooks)->toBeLessThan(self::LIMIT);
})->in('Feature/Hooks');
uses(Tests\LateSeedTestCase::class, RefreshDatabase::class)->in('Feature/LateSeed');
uses(Tests\TestCase::class, RefreshDatabase::class)->beforeEach(fn () => Tests\Once::work())->in('Feature/Once');
uses(Tests\TestCase::class, Illuminate\Foundation\Testing\DatabaseTransactions::class)->beforeEach(fn () => Tests\Once::work())->in('Feature/Kept');
PHP
# What a suite works out once for each process.
cat > app/tests/Once.php <<'PHP'
<?php

namespace Tests;

use Illuminate\Support\Facades\DB;

final class Once
{
    private static ?array $names = null;

    private static ?object $app = null;

    private static self $typed;

    private object $own;

    public static function work(): void
    {
        // A case in a process of its own is the first one that asks for it, whatever the pool did before.
        if (getenv('ONCE_TYPED')) {
            self::$typed ??= new self;
            self::$typed->own ??= app();
            if (self::$typed->own !== app()) {
                throw new \LogicException('It has the application of another case');
            }
        }
        // One that keeps the application of an earlier case, as no suite should.
        self::$app ??= app();
        self::$app->make('config');
        if (self::$names === null) {
            file_put_contents(getenv('MIGRATIONS_LOG').'.once', "work\n", FILE_APPEND);
            if ($sql = getenv('ONCE_SQL')) {
                $write = fn () => DB::connection('other')->statement($sql);
                getenv('ONCE_COMMITS') ? DB::connection('other')->transaction($write) : $write();
            }
            if (getenv('ONCE_CONNECTION')) {
                $GLOBALS['kept'] = new \PDO('pgsql:host='.config('database.connections.pgsql.host').';port='.config('database.connections.pgsql.port').';dbname=postgres', 'suite');
            }
        }
        self::$names ??= ['worked' => DB::table('users')->count()];
    }
}
PHP
# counts FILE NAMES: two cases that find only the users NAMES and write one more.
counts() {
    mkdir -p "$(dirname "app/tests/Feature/$1")"
    cat > "app/tests/Feature/$1" <<PHP
<?php

use Illuminate\Support\Facades\DB;

it('finds only the users of its database', function (int \$row) {
    expect(\App\Providers\AppServiceProvider::prepended())->toBeTrue();
    expect(DB::table('users')->pluck('name')->all())->toBe([$2]);
    DB::table('users')->insert(['name' => 'Left', 'email' => 'left@example.org', 'password' => 'x']);
    expect(DB::table('users')->count())->toBe(count([$2]) + 1);
})->with([1, 2]);
PHP
}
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
counts ConnectedAfter/SecondTest.php ''
counts Once/OnceTest.php ''
mkdir -p app/tests/Feature/Kept
cat > app/tests/Feature/Kept/KeptTest.php <<'PHP'
<?php

it('has what its setup writes once', function () {
    expect(Illuminate\Support\Facades\DB::connection('other')->table('kept')->count())->toBe(0);
});
PHP
for name in Path Reversed Recorded Config Listener Schema Before Connected OwnArtisan LateSeed Hooks; do counts "$name/${name}Test.php" ''; done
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
# They take longer than the first case of a process, also on a busy machine, so they go first in one that is shared:
# there Laravel does not migrate again after them.
for file in Mixed/FirstTest Order/SecondTest Own/OwnTest Twice/ATest Twice/CTest IdsAfter/FirstTest LazyAfter/FirstTest ConnectedAfter/FirstTest; do
    mkdir -p "app/tests/Feature/$(dirname $file)"
    cat > "app/tests/Feature/$file.php" <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('commits a row', function () {
    usleep(1000000);
    expect(\App\Providers\AppServiceProvider::prepended())->toBeTrue();
    DB::table('users')->insert(['name' => 'Committed', 'email' => 'committed@example.org', 'password' => 'x']);
    expect(DB::table('users')->count())->toBeGreaterThan(0);
});
PHP
done
# By far the longest, also on a busy machine: the next run starts it first.
sed -i.bak 's/usleep(1000000)/usleep(2000000)/' app/tests/Feature/Own/OwnTest.php
rm app/tests/Feature/Own/OwnTest.php.bak

mkdir -p app/tests/Feature/Traits
cat >> app/tests/Pest.php <<'PHP'
uses(Tests\TestCase::class, RefreshDatabase::class)->in('Feature/Traits/ATest.php');
uses(Tests\TruncateCase::class)->in('Feature/Traits/BTest.php', 'Feature/Traits/GTest.php');
uses(Tests\TestCase::class, Illuminate\Foundation\Testing\DatabaseMigrations::class)->in('Feature/Traits/CTest.php');
uses(Tests\TestCase::class, LazilyRefreshDatabase::class)->in('Feature/Traits/DTest.php', 'Feature/Traits/FTest.php', 'Feature/Traits/FurtherTest.php');
uses(Tests\TestCase::class)->afterEach(function () {
    // A persistent handle prevents repair before the idle lazy case. Truncation
    // must migrate the damaged database instead of trying to insert the hook row.
    if (getenv('PERSISTENT')) Illuminate\Support\Facades\DB::statement('drop table users');
})->in('Feature/Traits/ETest.php');
PHP
cat > app/tests/TruncateCase.php <<'PHP'
<?php
namespace Tests;

abstract class TruncateCase extends TestCase
{
    use \Illuminate\Foundation\Testing\DatabaseTruncation;

    protected function afterTruncatingDatabase(): void
    {
        \Illuminate\Support\Facades\DB::table('users')->insert(['name'=>'Hook','email'=>'hook@example.org','password'=>'x']);
    }
}
PHP
for letter in A B C D G; do
    count=0
    if [[ $letter == B ]]; then count=1; fi
    if [[ $letter == G ]]; then count="config('scratch.truncated')"; fi
    cat > "app/tests/Feature/Traits/${letter}Test.php" <<PHP
<?php
use Illuminate\Support\Facades\DB;

it('checks $letter', function () {
    expect(DB::table('users')->count())->toBe($count);
});
PHP
done
# No query between a case outside RefreshDatabase and the next truncation.
for letter in E F Further; do
    cat > "app/tests/Feature/Traits/${letter}Test.php" <<PHP
<?php
it('checks $letter', function () {
    expect(config('app.env'))->toBe('testing');
});
PHP
done
cat > traits.json <<'JSON'
{"tests/Feature/Traits/ATest.php":{"it checks A":7000},"tests/Feature/Traits/BTest.php":{"it checks B":6000},
 "tests/Feature/Traits/CTest.php":{"it checks C":5000},"tests/Feature/Traits/DTest.php":{"it checks D":4000},
 "tests/Feature/Traits/ETest.php":{"it checks E":3000},"tests/Feature/Traits/FTest.php":{"it checks F":2000},
 "tests/Feature/Traits/FurtherTest.php":{"it checks Further":1500},"tests/Feature/Traits/GTest.php":{"it checks G":1000}}
JSON
# In one shared worker, B must commit outside A's transaction, C must
# discard B's row, and D must truncate rather than migrate (the hook adds a row).
mkdir -p app/tests/Feature/Sequence
sed 's|Feature/Traits|Feature/Sequence|g' traits.json >sequence.json
for letter in A B C D; do
    file=Feature/Sequence/$letter"Test.php"
    base='Tests\TestCase::class, RefreshDatabase::class'
    count=0
    if [[ $letter == B ]]; then base='Tests\TestCase::class'; fi
    if [[ $letter == D ]]; then base='Tests\TruncateCase::class'; count=1; fi
    cat >>app/tests/Pest.php <<PHP
uses($base)->beforeEach(function () {
    file_put_contents(getenv('MIGRATIONS_LOG').'.order', '$letter '.getmypid()."\n", FILE_APPEND);
})->in('$file');
PHP
    cat >"app/tests/$file" <<PHP
<?php
use Illuminate\Support\Facades\DB;

it('checks $letter', function () {
    expect(DB::table('users')->count())->toBe($count);
    DB::table('users')->insert(['name'=>'$letter','email'=>'$letter@example.org','password'=>'x']);
    expect(DB::table('users')->count())->toBe($((count+1)));
});
PHP
done
# Native Pest uses the same four traits in order and a separate SQLite file.
(
    cd app
    touch native_testing native_other_testing
    export DB_CONNECTION=sqlite DB_DATABASE="$PWD/native_testing" MIGRATIONS_LOG="$work/native.log"
    vendor/bin/pest tests/Feature/Traits
    OTHER_DATABASE=1 OTHER_URL="sqlite:///$PWD/native_other_testing" vendor/bin/pest tests/Feature/Direct
    php -r 'exit((new PDO("sqlite:native_other_testing"))->query("select count(*) from logs")->fetchColumn()===1 ? 0 : 1);'
)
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
config locked '' '' 'LOCK_COPY = "1"'
config seeded 'seed = true' 'cached_boot = false' ''
# Without shared folders each case runs in a process of its own, forked from the pool.
config forked '' 'shared = []' "TASK_LOG = \"$work/tasks\""
config reading '' 'shared = []' 'READS_DATABASE = "1"'
config double '' 'shared = []
databases = ["double_testing", "123_testing", "other_testing"]' 'OTHER_DATABASE = "1"'
# With cached_boot = false the second connection of a shared case names the suite's database itself.
config direct '' 'cached_boot = false
databases = ["direct_testing", "other_testing"]' 'OTHER_DATABASE = "1"'
config once '' 'shared = []
databases = ["once_testing", "other_testing"]' 'OTHER_DATABASE = "1"'
# A connection that nobody can use.
config broken '' 'shared = []' 'BROKEN = "1"'
# The second connection's URL names the database for every case.
config linked '' 'shared = []
databases = ["linked_testing", "other_testing"]' "OTHER_DATABASE = \"1\"
OTHER_URL = \"pgsql://suite@127.0.0.1:$port/other_testing\""
# Its role is not a superuser, so it cannot compare the table with policies.
config silent '' 'shared = []' 'PDO_SILENT = "1"
DB_USERNAME = "limited"'
# Inputs created within the start second cannot certify a build.
sleep 1
# Probe the controller and a worker interrupted during replacement.
(
    cd app
    mkdir -p "$work/run/temp"
    export UNIT_SUITE_TEMP="$work/run/temp" UNIT_SUITE_QUEUE="$work/run" MIGRATIONS_LOG="$work/probe.log"
    export APP_ENV=testing DB_PORT="$port" DB_HOST=127.0.0.1 DB_USERNAME=suite
    # Laravel can print a bootstrap exception and exit zero. Require a completed probe.
    # Bound the probe itself if the lock timeout ever regresses.
    PGOPTIONS="-c statement_timeout=45000" DB_CONNECTION=pgsql DB_DATABASE=probe_testing php "$probe" | tee pg-probe.log
    grep -qx 'Verified PostgreSQL replacement' pg-probe.log
    DB_CONNECTION=sqlite DB_DATABASE=probe_testing READS_DATABASE=1 php "$probe" | tee sqlite-probe.log
    grep -qx 'Verified SQLite isolation' sqlite-probe.log
)
# SQLite, whose databases are files of the application's folder.
config lite '' '' ''
config traits '' '' ''
config persistent '' '' 'PERSISTENT = "1"'
config nested '' '' ''
sed -i.bak 's|^database = .*|database = "database/nested_testing"|;s/^DB_CONNECTION = .*/DB_CONNECTION = "sqlite"/' nested.toml
config absolute '' 'shared = []
databases = ["absolute_testing", "other_testing"]' "OTHER_DATABASE = \"1\"
OTHER_URL = \"sqlite:///$work/app/other_testing\""
config single '' 'shared = []
databases = ["single_testing", "other_testing"]' 'OTHER_DATABASE = "1"'
sed -i.bak 's/^DB_CONNECTION = .*/DB_CONNECTION = "sqlite"/' lite.toml single.toml persistent.toml traits.toml absolute.toml
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'create role limited login createdb'
"$bin" laravel-test suite translate --config plain.toml | tee translate.log
grep -q ' 0 incomplete files' translate.log
"$bin" laravel-test suite contexts --config plain.toml
# A newly written input in the same second as PHP startup deliberately prevents template reuse.
sleep 1

mkdir prepend
cat >prepend/loader.php <<'PHP'
<?php
define("PREPENDED", strlen(uniqid())===13 && is_dir(sys_get_temp_dir()));
PHP
echo "auto_prepend_file=$work/prepend/loader.php" >prepend/loader.ini
export PHP_INI_SCAN_DIR="${PHP_INI_SCAN_DIR:-}:$work/prepend"

# expect CONFIG MIGRATIONS ARGUMENTS...: the run passes and migrates that many times.
expect() {
    local name=$1 count=$2 log="$work/$1.migrations" ran
    shift 2
    : > "$log"
    "$bin" laravel-test suite test --config "$name.toml" "$@" > run.log 2>&1 || { cat run.log; exit 1; }
    ran=$(wc -l < "$log")
    if [[ $ran -ne $count ]]; then cat run.log; echo "$name $*: $ran migrations instead of $count"; exit 1; fi
}
# The next run needs a reusable mark. PHP must start after the second in which
# we wrote the template inputs, including the scanned loader.ini and loader.php.
sleep 1
expect plain 1 --workers 2 tests/Feature/Plain # The template.
expect plain 0 --workers 2 tests/Feature/Plain
expect plain 0 --workers 1 tests/Feature/Lazy
echo 'Verified that cases use the copy of the template without migrating it again'
# A disk that makes each commit wait. The runner looks when it builds the template.
set_wait() { psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc "alter system set commit_delay = $1" -c 'alter system set commit_siblings = 0' -c 'select pg_reload_conf()' >/dev/null; }
set_wait 3000
sleep 1
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'drop database plain_testing'
expect plain 1 --workers 1 tests/Feature/Plain # The template.
grep -q '^NOTE PostgreSQL waits' run.log || { cat run.log; exit 1; }
expect plain 0 --workers 1 tests/Feature/Plain
if grep -q '^NOTE PostgreSQL waits' run.log; then cat run.log; exit 1; fi
set_wait 0
echo 'Verified that the run that builds the template says that the disk is slow'
# What the template does not hold.
expect plain 1 --workers 1 tests/Feature/Seeded
expect plain 1 --workers 1 tests/Feature/Custom
expect seeded 2 --workers 1 tests/Feature/Plain
expect seeded 0 --workers 1 tests/Feature/Seeded
for name in Path Reversed Recorded Config Listener OwnArtisan Hooks; do expect plain 1 --workers 1 "tests/Feature/$name"; done
expect plain 0 --workers 1 tests/Feature/Schema
mkdir app/database/schema
touch app/database/schema/other-schema.sql
expect plain 2 --workers 1 tests/Feature/Schema # The template, whose files changed, and the case.
rm -r app/database/schema
expect plain 1 --workers 1 tests/Feature/Plain # The template.
sed -i.bak 's|<env name="APP_ENV"|<env name="BUILT_WITH" value="1"/><env name="APP_ENV"|' app/phpunit.xml
expect plain 1 --workers 1 tests/Feature/Plain # The template.
# Another role builds it again, though only the shell names it.
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'create role second superuser login'
DB_USERNAME=second expect plain 1 --workers 1 tests/Feature/Plain # The template.
DB_USERNAME=second expect plain 0 --workers 1 tests/Feature/Plain
expect plain 1 --workers 1 tests/Feature/Plain # The template.
# And so does another value of the shell for a name of .env.testing, as Laravel reads it.
printf '\xef\xbb\xbf"BUILT_FOR"=one\nSCRATCH=${TMPDIR}/scratch\n' | cat - app/.env > app/.env.testing
# This check needs a reusable mark. PHP cannot distinguish changes in the second it started.
sleep 1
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
# Later checks use the template built from this file.
sleep 1
expect plain 1 --workers 1 tests/Feature/Plain
echo 'Verified that Laravel migrates when the test case builds another database'
expect plain 0 --workers 2 tests/Feature/Plain tests/Feature/Connected
# A case that commits, in the same process and in one that ran before: the next one has a new copy, also
# when its application connects as it boots.
expect plain 0 --workers 1 tests/Feature/Mixed
expect plain 0 --workers 1 tests/Feature/Order
expect plain 0 --workers 1 tests/Feature/Before
expect plain 0 --workers 1 tests/Feature/ConnectedAfter
# The second run knows the durations, so the case that commits, the longest, goes first.
"$bin" laravel-test suite test --config plain.toml --workers 1 tests/Feature/Own tests/Feature/Later > run.log 2>&1 || { cat run.log; exit 1; }
expect plain 0 --workers 1 tests/Feature/Own tests/Feature/Later
[[ $(grep -m1 '^test result' run.log) == *' 1 passed'* ]] || { cat run.log; exit 1; }
echo 'Verified that the rows a case commits do not reach the next process or test case'
expect forked 1 --workers 1 tests/Feature/Plain # The template.
grep -qx terminated "$work/tasks"
expect forked 0 --workers 1 tests/Feature/Plain tests/Feature/Ids tests/Feature/LateSeed
for name in Mixed Twice IdsAfter LazyAfter ConnectedAfter; do expect forked 0 --workers 1 "tests/Feature/$name"; done
# The template is built again from the configuration that the cases read in it.
expect reading 2 --workers 1 tests/Feature/Plain
for name in Plain Mixed; do expect reading 0 --workers 1 "tests/Feature/$name"; done
expect double 1 --workers 1 tests/Feature/Other # The template. The second case has new copies of both databases.
expect direct 2 --workers 1 tests/Feature/Direct # The template and the case.
expect direct 1 --workers 1 tests/Feature/Direct # The row is not in the copies, which are the same.
expect linked 2 --workers 1 tests/Feature/Direct
expect linked 1 --workers 1 tests/Feature/Direct
expect once 1 --workers 1 tests/Feature/Once # The template.
# work COUNT: that many processes of that run worked it out.
work() {
    if [[ $(grep -c '^work$' once.migrations.once) -ne $1 ]]; then cat run.log; cat once.migrations.once; echo "It was not worked out $1 times"; exit 1; fi
    rm once.migrations.once
}
work 2
UNIT_WARM=1 expect once 0 --workers 1 tests/Feature/Once
work 1
if grep -q '^NOTE each process' run.log; then cat run.log; exit 1; fi
# The pool begins again when its slots cannot share what the setup leaves, and each of them works it out.
sed 's/^OTHER_DATABASE.*/&\nONCE_SQL = "create table if not exists mark (id int)"/' once.toml > once-writes.toml
sed 's/^OTHER_DATABASE.*/&\nONCE_CONNECTION = "1"/' once.toml > once-connects.toml
sed 's/^OTHER_DATABASE.*/&\nONCE_TYPED = "1"/' once.toml > once-typed.toml
for name in once-writes:'writes outside a transaction: create table' once-connects:'leaves a connection open' once-typed:'leaves in Tests.Once::\$typed what'; do
    UNIT_WARM=1 "$bin" laravel-test suite test --config "${name%%:*}.toml" --workers 1 tests/Feature/Once > run.log 2>&1 || { cat run.log; exit 1; }
    grep -q "^NOTE each process of this run sets up its own statics: its setup ${name#*:}" run.log || { cat run.log; exit 1; }
    work 3
done
# Nothing of that empty case stays in the database, which these cases don't make again: the setup writes it once.
sed 's/^OTHER_DATABASE.*/&\nONCE_SQL = "create table kept (id int)"/' once.toml > once-kept.toml
sed 's/^ONCE_SQL.*/&\nONCE_COMMITS = "1"/' once-kept.toml > once-commits.toml
for name in once-kept once-commits; do
    psql -h 127.0.0.1 -p "$port" -U suite -d other_testing_test_1 -qc 'drop table if exists kept'
    UNIT_WARM=1 "$bin" laravel-test suite test --config "$name.toml" --workers 1 tests/Feature/Kept > run.log 2>&1 || { cat run.log; exit 1; }
    grep -q '^NOTE each process of this run sets up its own statics: its setup writes outside a transaction: create table kept' run.log || { cat run.log; exit 1; }
    work 2
done
echo 'Verified that the pool hands its slots what a suite works out once for each process'
expect broken 3 --workers 1 tests/Feature/Plain # The template and both cases.
# While a worker's rows are not committed, autovacuum would tell PostgreSQL that its tables are empty.
tables=$(psql -h 127.0.0.1 -p "$port" -U suite -d plain_testing_test_1 -Atc "select count(*) from pg_class where relkind = 'r' and relnamespace = 'public'::regnamespace and reloptions is distinct from '{autovacuum_enabled=false}'")
[[ $tables == 0 ]] || { echo "Autovacuum reads $tables tables of a copy"; exit 1; }
expect silent 1 --workers 1 tests/Feature/Plain # The template. Each case has a new copy.
left=$(psql -h 127.0.0.1 -p "$port" -U suite -d postgres -Atc "select count(*) from pg_database where datname like '%\_was' or datname like '%\_new'")
[[ $left == 0 ]] || { echo "$left replaced databases were not dropped"; exit 1; }
echo 'Verified that a later process uses the database again when no case changed it, and a new copy when one did'
# A committed row on a persistent PDO must not survive the next RefreshDatabase.
# Place the commit between two refreshes so Laravel's migrated flag is already set.
cat > mixed.json <<'JSON'
{"tests/Feature/Mixed/FirstTest.php":{"it commits a row":2000},
 "tests/Feature/Mixed/SecondTest.php":{"it finds only the users of its database with data set \"(1)\"":3000,
 "it finds only the users of its database with data set \"(2)\"":1000}}
JSON
cp mixed.json locked.json
expect locked 2 --timings locked.json --workers 1 tests/Feature/Mixed # Template and one migration after the lock timeout.
grep -q 'replacement lock.*Laravel will migrate' run.log || { cat run.log; exit 1; }
cp traits.json damaged.json
expect traits 2 --timings traits.json --workers 1 tests/Feature/Traits
expect traits 0 --timings sequence.json --workers 1 tests/Feature/Sequence
[[ $(cut -d' ' -f1 traits.migrations.order | tr -d '\n') == ABCD ]]
[[ $(cut -d' ' -f2 traits.migrations.order | sort -u | wc -l) -eq 1 ]]
grep -q 'Application::for_body()' translated/Feature/Sequence/ATest.rs
echo 'Verified refresh, commit, refresh and truncation in order with shared fixture startup'
expect persistent 3 --timings mixed.json --workers 1 tests/Feature/Mixed
expect persistent 4 --timings damaged.json --workers 1 tests/Feature/Traits
expect nested 1 --workers 2 tests/Feature/Plain
expect nested 0 --workers 2 tests/Feature/Plain
# A different suite treats these files as inputs. Move them out of database/
# before the next build so their recent ctime cannot suppress its mark.
mkdir finished
mv app/database/nested_testing* finished/
# The target, its link and the worker files must not invalidate their own mark.
touch app/target_testing
ln -s ../target_testing app/database/link_testing
sed 's/nested/link/g' nested.toml >link.toml
expect link 1 --workers 1 tests/Feature/Plain
expect link 0 --workers 1 tests/Feature/Plain
mv app/database/link_testing* finished/
expect lite 1 --workers 2 tests/Feature/Plain # The template.
expect lite 0 --workers 2 tests/Feature/Plain
expect lite 1 --workers 1 tests/Feature/Seeded
for name in Lazy Ids Mixed Order Before ConnectedAfter; do expect lite 0 --workers 1 "tests/Feature/$name"; done
rm app/lite_testing
expect lite 1 --workers 1 tests/Feature/Plain # The template.
# The URL overrides database. Only the worker should see the committed log row.
expect absolute 1 --workers 1 tests/Feature/Direct
php -r 'foreach (["other_testing"=>0,"other_testing_test_1"=>1] as $file=>$count) {
    if ((new PDO("sqlite:app/$file"))->query("select count(*) from logs")->fetchColumn()!==$count) exit(1);
}'
expect single 1 --workers 1 tests/Feature/Plain # The template.
for name in Plain Ids Mixed IdsAfter LazyAfter ConnectedAfter Other; do expect single 0 --workers 1 "tests/Feature/$name"; done
# [template] empties every one of `databases`: none that is not of tests.
config landlords '' 'databases = ["landlords_testing", "landlord"]' ''
sed 's/^DB_CONNECTION = .*/DB_CONNECTION = "sqlite"/' landlords.toml > landlords-lite.toml
psql -h 127.0.0.1 -p "$port" -U suite -d postgres -qc 'create database landlord'
psql -h 127.0.0.1 -p "$port" -U suite -d landlord -qc 'create table kept as select 1 as id'
php -r '(new PDO("sqlite:app/landlord"))->exec("create table kept as select 1 as id");'
for name in landlords landlords-lite; do
    if "$bin" laravel-test suite test --config "$name.toml" --workers 1 tests/Feature/Plain > run.log 2>&1; then cat run.log; echo "$name emptied a database that is not of tests"; exit 1; fi
    # Laravel's console cuts a message in lines of 80.
    tr -s ' \n' ' ' < run.log | grep -qF 'so each name must end with testing or test: "landlord" does not' || { cat run.log; exit 1; }
done
[[ $(psql -h 127.0.0.1 -p "$port" -U suite -d landlord -Atqc 'select count(*) from kept') == 1 ]]
php -r 'exit((int) (new PDO("sqlite:app/landlord"))->query("select count(*) from kept")->fetchColumn()===1 ? 0 : 1);'
sed '/^\[template\]/d' landlords.toml > landlords-plain.toml
"$bin" laravel-test suite test --config landlords-plain.toml --workers 1 tests/Feature/Plain > run.log 2>&1 || { cat run.log; exit 1; }
[[ $(psql -h 127.0.0.1 -p "$port" -U suite -d landlord -Atqc 'select count(*) from kept') == 1 ]]
echo 'Verified the same with SQLite'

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
// Each change twice: compared with nothing known, and after an answer that says up to which transaction it holds.
foreach ([[$same, true, false], [$other, false, false], [$same, true, true], [$other, false, true]] as [$changes, $expected, $asked]) {
    foreach ($changes as $name => $statements) {
        $server->exec('drop database if exists changes_test');
        $server->exec('create database changes_test template seeded_testing strategy '.($asked ? 'wal_log' : 'file_copy'));
        $pdo = $connect('changes_test');
        $first ??= $sequences($pdo);
        $checked = null;
        if ($asked && !TemplateState::restore($pdo, $state, $checked)) { echo "A copy is not its template\n"; ++$failed; }
        foreach (array_filter((array) $statements) as $statement) $pdo->exec($statement);
        $pdo = null;
        $pdo = $connect('changes_test');
        try { $kept = TemplateState::restore($pdo, $state, $checked); } catch (PDOException) { $kept = false; }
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
$open = null;
// Without a commit since the last answer, it does not compare again. A transaction of another database can
// still be open then, and one that commits, there too, makes it compare.
$server->exec('drop database if exists changes_test');
$server->exec('create database changes_test template seeded_testing strategy file_copy');
$pdo = $connect('changes_test');
$elsewhere = $connect('postgres');
$elsewhere->exec('create table if not exists elsewhere (id int)');
$wrong = ['answers' => ['another']] + $state;
for ($attempt = 0; ; ++$attempt) {
    $elsewhere->exec('begin; insert into elsewhere values (1)');
    $checked = null;
    if (!TemplateState::restore($pdo, $state, $checked)) throw new RuntimeException('Cannot establish the initial comparison');
    $before = $checked;
    $pdo->exec("begin; $user; savepoint a; delete from users; rollback");
    $kept = TemplateState::restore($pdo, $wrong, $checked);

    // Check the precondition independently, while our other writer is still open. Even autovacuum
    // can commit in this server-wide interval. Only repeat a contaminated trial, never a failed assertion.
    $interference = $pdo->query("select exists (
        select from generate_series($before::bigint, pg_snapshot_xmax(pg_current_snapshot())::text::bigint - 1) x
        where pg_xact_status(x::text::xid8) = 'committed'
    )::int")->fetchColumn();
    $elsewhere->exec('commit');
    if (!$interference) break;
    if ($attempt === 9) throw new RuntimeException('Could not observe an interval without another commit');
}
if (!$kept) { echo "It compared again without a commit\n"; ++$failed; }
$checked = $before;
if (TemplateState::restore($pdo, $wrong, $checked)) { echo "It did not compare after a commit\n"; ++$failed; }
// A prepared transaction is of no session, and commits later.
if ($pdo->query('show max_prepared_transactions')->fetchColumn() > 0) {
    $checked = null;
    TemplateState::restore($pdo, $state, $checked);
    $pdo->exec("begin; $user; prepare transaction 'later'");
    TemplateState::restore($pdo, $state, $checked);
    $pdo->exec("commit prepared 'later'");
    if (TemplateState::restore($pdo, $state, $checked)) { echo "Wrong answer after a prepared transaction\n"; ++$failed; }
}
exit($failed ? 1 : 0);
PHP
php changes.php "$OLDPWD/migration/runner/template.php" "$port"
echo 'Verified that every committed change is found, and that what rolls back is not one'

# Compare each translated closure with Pest, including failures next to passing controls.
echo '<?php namespace App; interface ReviewApi { public function send(): string; }' > app/app/ReviewApi.php
review=tests/Feature/Own/ReviewTest.php
cat > "app/$review" <<'PHP'
<?php
use App\ReviewApi;
it('rejects unmet mock',function () {
    $m=$this->createMock(ReviewApi::class);
    $m->expects($this->once())->method('send')->willReturn('b');
    expect(1)->toBe(1);
});
it('counts mock alone',function () {
    $m=$this->createMock(ReviewApi::class);
    $m->expects($this->once())->method('send')->willReturn('b');
    $m->send();
});
it('json 5 value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => 5]);
    $this->getJson('/review')->assertJson(['id' => str('5')]);
});
it('json 5.5 value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => 5.5]);
    $this->getJson('/review')->assertJson(['id' => str('5.5')]);
});
it('json null value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => null]);
    $this->getJson('/review')->assertJson(['id' => str('')]);
});
it('json false value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => false]);
    $this->getJson('/review')->assertJson(['id' => str('')]);
});
it('json true value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => true]);
    $this->getJson('/review')->assertJson(['id' => str('foo')]);
});
it('json text value',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['id' => '5']);
    $this->getJson('/review')->assertJson(['id' => str('5')]);
});
it('json order',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['user' => ['name' => 'A','id' => 1]]);
    $this->getJson('/review')->assertExactJson(['user' => (object)['name' => 'A','id' => 1]]);
});
it('json empty',function () {
    Illuminate\Support\Facades\Route::get('/review',fn() => ['user' => []]);
    $this->getJson('/review')->assertExactJson(['user' => new stdClass]);
});
it('closure argument',function (int $n) {
    Illuminate\Support\Facades\Mail::fake();
    Illuminate\Support\Facades\Mail::to('a@example.org')->send(new Illuminate\Mail\Mailable);
    $n = fn() => true;
    Illuminate\Support\Facades\Mail::assertSent(Illuminate\Mail\Mailable::class,$n);
})->with([2]);
PHP
if (cd app && vendor/bin/pest "$review" --log-junit ../review.xml > ../pest.log 2>&1); then exit 1; fi
"$bin" laravel-test suite translate --config plain.toml "$review"
"$bin" laravel-test suite contexts --config plain.toml
if "$bin" laravel-test suite test --config plain.toml --workers 1 "$review" > review.log 2>&1; then exit 1; fi
grep -q 'never invoked' review.log || { cat review.log; exit 1; }
php <<'PHP'
<?php
$expected = $actual = [];
foreach (simplexml_load_file('review.xml')->xpath('//testcase') as $case) {
    $name = explode(' with data set', (string) $case['name'])[0];
    $expected[$name] = isset($case->failure) || isset($case->error) ? 'FAIL' : 'PASS';
    if ($name === 'it counts mock alone' && (int) $case['assertions'] !== 1) exit(1);
}
foreach (file('review.log') as $line) {
    if (preg_match('/^(PASS|FAIL) .*ReviewTest.php: (it .+)$/', $line, $match)) {
        $actual[explode(' with data set', $match[2])[0]] = $match[1];
    }
}
if (count($expected) !== 11 || array_count_values($expected)['FAIL'] !== 7 || $actual != $expected) {
    var_dump($expected, $actual);
    exit(1);
}
PHP

# The failing static method needs whole PHP even when its neighbours translate.
contract=tests/Feature/Own/AbstractReviewTest.php
echo '<?php namespace Tests\Feature\Own; abstract class AbstractReviewTest extends \Tests\TestCase { public function test_contract(): void {} }' > "app/$contract"
review=tests/Feature/Own/ClassReviewTest.php
cat > "app/$review" <<'PHP'
<?php
namespace Tests\Feature\Own;

use App\ReviewApi;
use PHPUnit\Framework\Attributes\TestWith;

abstract class ReviewContract extends \Tests\TestCase
{
    public function test_inherited(): void { $this->assertTrue(true); }
}

trait ReviewExamples
{
    public function test_trait(): void { $this->assertTrue(true); }
}

class ClassReviewTest extends ReviewContract
{
    use ReviewExamples;

    private static bool $ready = false;

    #[\PHPUnit\Framework\Attributes\BeforeClass]
    public static function start(): void { self::$ready = true; }

    #[\PHPUnit\Framework\Attributes\AfterClass]
    public static function finish(): void { self::$ready = false; }

    public function test_ready(): void { $this->assertTrue(self::$ready); }

    public static function invalidEmails(): array { return [404=>[1],500=>[2],'a'=>[3],[4]]; }

    #[\PHPUnit\Framework\Attributes\DataProvider('invalidEmails')]
    public function test_invalid_emails(int $value): void { $this->assertGreaterThan(0,$value); }

    #[\PHPUnit\Framework\Attributes\DoesNotPerformAssertions]
    public function test_opt_out(): void {}

    public function test_runtime_opt_out(): void { $this->expectNotToPerformAssertions(); }

    public function test_mock_only(): void
    {
        $api = $this->createMock(ReviewApi::class);
        $api->expects($this->once())->method('send')->willReturn('b');
        $api->send();
    }

    public function test_unmet(): void
    {
        $api = $this->createMock(ReviewApi::class);
        $api->expects($this->once())->method('send');
        $this->assertTrue(true);
    }

    public static function test_static_failure(): void
    {
        self::assertTrue(false);
    }

    #[TestWith([false], 'bad')]
    #[TestWith([true], 'good')]
    public function test_rows(bool $value): void
    {
        $this->assertTrue($value);
    }
}
PHP
perl -pe 's/^\[translate\]\n/$&untranslated = "php"\n/' plain.toml > classes.toml
if (cd app && vendor/bin/pest "$review" --log-junit ../classes.xml > ../pest.log 2>&1); then exit 1; fi
if "$bin" laravel-test suite test --config classes.toml --workers 1 "$review" "$contract" > classes.log 2>&1; then exit 1; fi
grep -q 'never invoked' classes.log || { cat classes.log; exit 1; }
php <<'PHP'
<?php
$expected = $actual = [];
foreach (simplexml_load_file('classes.xml')->xpath('//testcase') as $case) {
    $expected[lcfirst((string) $case['name'])] = isset($case->failure) || isset($case->error) ? 'FAIL' : 'PASS';
}
foreach (file('classes.log') as $line) {
    if (preg_match('/^(PASS|FAIL) .*ClassReviewTest.php: (.+)$/', $line, $match)) $actual[$match[2]] = $match[1];
}
if (count($expected) !== 14 || array_count_values($expected)['FAIL'] !== 3 || $actual != $expected) {
    var_dump($expected, $actual);
    exit(1);
}
PHP

# Invalid UTF-8 in a Pest-generated label must not hide a file or merge two rows.
binary=tests/Feature/Own/BinaryDatasetTest.php
cat > "app/$binary" <<'PHP'
<?php
function binaryDatasetRows(): array
{
    return [["\xff", 'ff'], ["\xef\xbf\xbd", 'efbfbd'], ["\xfe", 'fe']];
}

it('translates a computed binary row', function (string $bytes, string $hex): void {
    expect(bin2hex($bytes))->toBe($hex);
})->with(fn () => binaryDatasetRows());

it('replays a binary row in PHP', function (string $bytes, string $hex): void {
    goto verify;
    verify:
    expect(bin2hex($bytes))->toBe($hex);
})->with(fn () => binaryDatasetRows());
PHP
# Pest can emit invalid XML when JUnit uses the original bytes as a name.
(cd app && vendor/bin/pest "$binary" --fail-on-skipped --fail-on-risky --log-events-text ../binary-events.log)
[[ $(LC_ALL=C grep -ac '^Test Passed (' binary-events.log) -eq 6 ]]
"$bin" laravel-test suite test --config classes.toml --workers 1 --report binary.json "$binary"
php <<'PHP'
<?php
$report = json_decode(file_get_contents('binary.json'),true,flags:JSON_THROW_ON_ERROR);
if ($report['expected'] !== 6 || $report['passed'] !== 6 || $report['whole_in_php'] !== 3 ||
    $report['skipped'] !== 0 || $report['failed'] || $report['untranslated']) exit(1);
PHP

# A test case of the project whose artisan() has types keeps it, in a file and in a class that run whole.
typed=tests/Feature/OwnArtisan
cat > "app/$typed/WholeTest.php" <<'PHP'
<?php
it('runs whole with the artisan() of its test case', function () {
    goto verify;
    verify:
    $this->assertDatabaseCount('users', 0);
});
PHP
cat > "app/$typed/ClassTest.php" <<'PHP'
<?php
namespace Tests\Feature\OwnArtisan;
abstract class TypedBase extends \Tests\OwnArtisanTestCase {
    use \Illuminate\Foundation\Testing\RefreshDatabase;
}
class ClassTest extends TypedBase {
    public function test_local(): void { $this->assertDatabaseCount('users', 0); }
}
PHP
# A listener and a job that the case runs see what it bound, though their dispatchers came with the worker's application.
cat > app/app/Providers/BoundServiceProvider.php <<'PHP'
<?php

namespace App\Providers;

use Illuminate\Contracts\Bus\Dispatcher;
use Illuminate\Support\ServiceProvider;

class BoundServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        $this->app->make(Dispatcher::class);
    }
}
PHP
cp app/bootstrap/providers.php providers.php
sed 's|^\];|    App\\Providers\\BoundServiceProvider::class,\n];|' providers.php > app/bootstrap/providers.php
grep -q Bound app/bootstrap/providers.php
mkdir -p app/app/Jobs
cat > app/app/Jobs/Greets.php <<'PHP'
<?php

namespace App\Jobs;

use Illuminate\Contracts\Container\Container;
use Illuminate\Foundation\Bus\Dispatchable;

class Greets
{
    use Dispatchable;

    public static array $said = [];

    public function handle(Container $container): void
    {
        self::$said[] = $container->make('greeting');
    }
}
PHP
mkdir -p app/app/Listeners
cat > app/app/Listeners/Hears.php <<'PHP'
<?php

namespace App\Listeners;

use App\Jobs\Greets;
use Illuminate\Contracts\Container\Container;

class Hears
{
    public function __construct(private Container $container) {}

    public function handle(): void
    {
        Greets::$said[] = $this->container->make('greeting');
    }
}
PHP
cat > "app/$typed/BoundTest.php" <<'PHP'
<?php

use App\Jobs\Greets;
use App\Listeners\Hears;
use Illuminate\Support\Facades\Event;

it('binds for its jobs and its listeners', function (string $greeting) {
    Greets::$said = [];
    app()->instance('greeting', $greeting);
    Event::listen('asked', Hears::class);
    Greets::dispatchSync();
    event('asked');
    expect(Greets::$said)->toBe([$greeting, $greeting]);
})->with(['one', 'two']);
PHP
"$bin" laravel-test suite test --config classes.toml --workers 1 "$typed/BoundTest.php" > bound.log 2>&1 || { cat bound.log; exit 1; }
grep -q '2 passed, 0 skipped, 0 failed of 2 cases' bound.log || { cat bound.log; exit 1; }
cp providers.php app/bootstrap/providers.php
"$bin" laravel-test suite test --config classes.toml --workers 1 "$typed/WholeTest.php" "$typed/ClassTest.php" > typed.log 2>&1 || { cat typed.log; exit 1; }
grep -q '2 passed, 0 skipped, 0 failed of 2 cases' typed.log || { cat typed.log; exit 1; }

# A skipped class never reaches its test or afterClass. The inherited case
# runs whole and the local one translates. Two more classes share the worker.
hooks=tests/Feature/ClassHooks
mkdir -p "app/$hooks"
for name in Skip Incomplete First Second; do
    cat > "app/$hooks/${name}Test.php" <<PHP
<?php
namespace Tests\Feature\ClassHooks;
abstract class ${name}Base extends \Tests\TestCase {
    use \Illuminate\Foundation\Testing\RefreshDatabase, \Illuminate\Foundation\Testing\WithFaker;
    public function test_inherited(): void { \$this->assertDatabaseCount('users', 0); }
}
class ${name}Test extends ${name}Base {
    public function test_local(): void { \$this->assertDatabaseCount('users', 0); }
PHP
    case "$name" in
        Skip) echo 'public static function setUpBeforeClass(): void { self::markTestSkipped("skip class"); }' ;;
        Incomplete) echo '#[\PHPUnit\Framework\Attributes\BeforeClass] public static function check(): void { self::markTestIncomplete("incomplete class"); }' ;;
    esac >> "app/$hooks/${name}Test.php"
    if [[ $name == Skip || $name == Incomplete ]]; then
        echo 'public static function tearDownAfterClass(): void { throw new \Exception("unexpected cleanup"); }' >> "app/$hooks/${name}Test.php"
    fi
    echo '}' >> "app/$hooks/${name}Test.php"
done
(cd app && DB_CONNECTION=sqlite DB_DATABASE=:memory: MIGRATIONS_LOG="$work/hooks.migrations" vendor/bin/pest "$hooks" --colors=never --log-events-text "$work/hooks-events.log" > "$work/hooks-pest.log" 2>&1) || { cat hooks-pest.log; exit 1; }
# PHPUnit skips each class as a whole, and the default printer of Pest omits it.
for name in Skip Incomplete; do grep -q "Test Suite Skipped (.*${name}Test, " hooks-events.log || { cat hooks-pest.log hooks-events.log; exit 1; }; done
"$bin" laravel-test suite test --config classes.toml --workers 1 "$hooks" > hooks.log 2>&1 || { cat hooks.log; exit 1; }
for method in local inherited; do
    for name in Skip Incomplete; do grep -q "^SKIP .*${name}Test.php: $method$" hooks.log || { cat hooks.log; exit 1; }; done
    for name in First Second; do grep -q "^PASS .*${name}Test.php: $method$" hooks.log || { cat hooks.log; exit 1; }; done
done
grep -q '4 cases were scheduled to run whole' hooks.log || { cat hooks.log; exit 1; }

review=tests/Feature/Own/RiskyReviewTest.php
cat > "app/$review" <<'PHP'
<?php
namespace Tests\Feature\Own;
class RiskyReviewTest extends \Tests\TestCase
{
    public function test_nothing(): void {}
    public function assertCustom(): void {}
    public function test_helper(): void { $this->assertCustom(); }
}
PHP
if (cd app && vendor/bin/pest "$review" --fail-on-risky > ../risky-pest.log 2>&1); then exit 1; fi
if "$bin" laravel-test suite test --config classes.toml --workers 1 "$review" > risky.log 2>&1; then exit 1; fi
for name in nothing helper; do
    grep -q "FAIL .*RiskyReviewTest.php: $name" risky.log || { cat risky.log; exit 1; }
done

# A command gets the double of its case, also when the case has a process of its own.
mkdir -p app/app/Console/Commands
cat > app/app/Console/Commands/RateCommand.php <<'PHP'
<?php
namespace App\Console\Commands;
class Rates { public function today(): string { return 'the real one'; } }
class RateCommand extends \Illuminate\Console\Command {
    protected $signature = 'rate:today';
    public function handle(Rates $rates): void { $this->line($rates->today()); }
}
PHP
rate=tests/Feature/Own/RateCommandTest.php
cat > "app/$rate" <<'PHP'
<?php
it('gives its double to the command', function () {
    $this->mock(App\Console\Commands\Rates::class)->shouldReceive('today')->once()->andReturn('the double');
    $this->artisan('rate:today')->expectsOutput('the double')->assertSuccessful();
});
it('gives the service again to the next one', function () {
    $this->artisan('rate:today')->expectsOutput('the real one')->assertSuccessful();
});
PHP
for name in plain forked; do
    "$bin" laravel-test suite test --config "$name.toml" --workers 1 "$rate" > rate.log 2>&1 || { cat rate.log; exit 1; }
    grep -q '2 passed; 0 failed' rate.log || { cat rate.log; exit 1; }
done

bash "$migration/verify-mock-boundary.sh" "$migration" "$bin"
