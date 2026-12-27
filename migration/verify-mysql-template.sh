#!/usr/bin/env bash
# A local MySQL or MariaDB service, PHP 8.4+ with pdo_mysql and pcntl, Composer and Rust.
# Give DB_USERNAME all privileges on testing%.* only. DB_SOCKET or DB_PORT selects the service.
set -euo pipefail
cd "$(dirname "$0")/.."
export DB_USERNAME=${DB_USERNAME:-suite} DB_PORT=${DB_PORT:-3306} DB_HOST=127.0.0.1
export DB_SOCKET=${DB_SOCKET:-} DB_PASSWORD=${DB_PASSWORD:-}
lock_probe="$PWD/migration/verify-hook-lock.php"
php migration/verify-mysql-template.php
cargo build --locked --bin cargo-laravel-test
bin=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
work=$(mktemp -d)
database=testing_$(php -r 'echo bin2hex(random_bytes(6));')_test
cleanup() {
    php -r '
        $dsn = getenv("DB_SOCKET") ? "unix_socket=".getenv("DB_SOCKET") : "host=127.0.0.1;port=".getenv("DB_PORT");
        $pdo = new PDO("mysql:$dsn",getenv("DB_USERNAME"),getenv("DB_PASSWORD"));
        foreach (["","_test_1","_test_2","_test_3","_test_4"] as $suffix) $pdo->exec("drop database if exists ".$argv[1].$suffix);
    ' "$database"
    rm -rf -- "$work"
}
trap cleanup EXIT
cd "$work"
composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
(
    cd app
    rm -rf tests/Feature/* tests/Unit/*
    composer remove --dev phpunit/phpunit --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet
)
mkdir translated
cat >app/app/Providers/AppServiceProvider.php <<'PHP'
<?php

namespace App\Providers;

use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\RateLimiter;
use Illuminate\Support\ServiceProvider;

class AppServiceProvider extends ServiceProvider
{
    public function boot(): void
    {
        if (getenv('ALIAS_DB') && config('database.default')==='mysql') {
            config(['database.connections.alias'=>['url'=>'mysql://127.0.0.1/'.getenv('ALIAS_URL_DB')]+config('database.connections.mysql')]);
            $this->app['db']->connection('alias');
            $factory = $this->app['db.factory'];
            $this->app['db']->extend('custom',static fn($config,$name) => $factory->make(['driver'=>'mysql']+$config,$name));
            config(['database.connections.other'=>['driver'=>'custom','database'=>getenv('ALIAS_DB')]+config('database.connections.mysql')]);
            if (getenv('TEST_TOKEN')) $this->app['db']->connection('other')->getPdo();
        }
        if (getenv('CHECK_CALLBACK')) {
            \Illuminate\Support\Facades\ParallelTesting::setUpProcess(function (int $token) {
                $db = $this->app['db']->connection();
                $name = $db->getDatabaseName().'_test_'.$token;
                if (!$db->scalar('select count(*) from information_schema.schemata where schema_name=?',[$name])) {
                    $db->statement("create database `$name`");
                    file_put_contents(getenv('CHECK_CALLBACK'),$name);
                }
            });
        }
        if (getenv('CHECK_CACHE')) {
            Cache::put('at-boot',42);
            RateLimiter::attempts('login');
        }
    }
}
PHP
cat >app/tests/TestCase.php <<'PHP'
<?php

namespace Tests;

abstract class TestCase extends \Illuminate\Foundation\Testing\TestCase
{
    protected $seed = true;
}
PHP
cat >app/app/SeedValue.php <<'PHP'
<?php

namespace App;

class SeedValue
{
    public const VALUE = 41;
}
PHP
cat >app/database/seeders/DatabaseSeeder.php <<'PHP'
<?php

namespace Database\Seeders;

class DatabaseSeeder extends \Illuminate\Database\Seeder
{
    public function run(): void
    {
        static $counter = 0;
        file_put_contents(getenv('MIGRATIONS_LOG').'.seed', ++$counter.':'.\App\SeedValue::VALUE."\n",FILE_APPEND);
        if (is_file(getenv('MIGRATIONS_LOG').'.touch')) {
            $file = app_path('SeedValue.php');
            touch($file,filemtime($file));
        }
    }
}
PHP
cat >app/tests/Pest.php <<'PHP'
<?php

pest()->extend(Tests\TestCase::class)->use(Illuminate\Foundation\Testing\RefreshDatabase::class)->in('Feature');
PHP
mkdir app/tests/Sequence
cat >>app/tests/Pest.php <<'PHP'
uses(Tests\TestCase::class, Illuminate\Foundation\Testing\RefreshDatabase::class)->in('Sequence/ATest.php','Sequence/DTest.php');
uses(Tests\TruncateCase::class)->in('Sequence/BTest.php');
uses(Tests\TestCase::class)->in('Sequence/CTest.php');
PHP
cat >app/tests/TruncateCase.php <<'PHP'
<?php

namespace Tests;

abstract class TruncateCase extends TestCase
{
    use \Illuminate\Foundation\Testing\DatabaseTruncation;

    protected function afterTruncatingDatabase(): void
    {
        \Illuminate\Support\Facades\DB::table('notes')->insert(['n'=>7]);
    }
}
PHP
for letter in A D; do
    cat >"app/tests/Sequence/${letter}Test.php" <<PHP
<?php
use Illuminate\Support\Facades\DB;

it('refreshes $letter', function () {
    expect(DB::table('notes')->count())->toBe(0);
});
PHP
done
cat >app/tests/Sequence/BTest.php <<'PHP'
<?php
use Illuminate\Support\Facades\DB;

it('truncates', function () {
    expect(DB::table('notes')->pluck('n')->all())->toBe([7]);
});
PHP
cat >app/tests/Sequence/CTest.php <<'PHP'
<?php
use Illuminate\Support\Facades\DB;

it('commits outside refresh', function () {
    expect(DB::table('notes')->count())->toBe(1);
    DB::beginTransaction();
    DB::table('notes')->insert(['n'=>8]);
    DB::commit();
});
PHP
cat >sequence.json <<'JSON'
{"tests/Sequence/ATest.php":{"it refreshes A":4000},"tests/Sequence/BTest.php":{"it truncates":3000},
 "tests/Sequence/CTest.php":{"it commits outside refresh":2000},"tests/Sequence/DTest.php":{"it refreshes D":1000}}
JSON
cat >app/database/migrations/2030_01_01_000000_count_runs.php <<'PHP'
<?php

use Illuminate\Database\Migrations\Migration;
use Illuminate\Support\Facades\DB;

return new class extends Migration
{
    public function up(): void
    {
        file_put_contents(getenv('MIGRATIONS_LOG'),"run\n",FILE_APPEND | LOCK_EX);
        DB::statement('create table notes (id int auto_increment primary key, n int) auto_increment=21');
        if (getenv('BIG_SEED')) DB::table('notes')->insert(array_fill(0,1025,['n'=>1]));
        if (getenv('WITH_VIEW')) DB::statement('create view listed as select * from notes');
    }
};
PHP
cat >app/tests/Feature/CommitTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('starts again after a commit', function (int $row) {
    expect(DB::connection('alias')->getDatabaseName())->toBe(DB::connection()->getDatabaseName());
    expect(DB::connection('alias')->scalar('select database()'))->toBe(DB::connection()->getDatabaseName());
    expect(DB::connection('other')->scalar('select database()'))->toBe(DB::connection()->getDatabaseName());
    // The prepare processes have exited. Their PDO destructors must not release the guard.
    expect(DB::scalar('select is_used_lock(?)', [getenv('LOCK_NAME')]))->not->toBeNull();
    expect(DB::table('notes')->count())->toBe(0);
    expect(DB::table('notes')->insertGetId(['n'=>$row]))->toBe(21);
    DB::commit();
})->with([1,2,3,4,5,6,7,8]);
PHP
cat >app/tests/Feature/RetryTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('retries after the obstruction is gone', function (int $step) {
    expect(DB::table('notes')->count())->toBe(0);
    DB::commit();
    if ($step===1) DB::statement('create view obstruction as select 1 as n');
    if ($step===2) {
        DB::statement('drop view if exists obstruction');
        DB::table('notes')->insert(['n'=>1]);
    }
})->with([1,2,3]);
PHP
cat >app/tests/Feature/LargeTest.php <<'PHP'
<?php

it('runs the migration for large seeds', function () {
    expect(\Illuminate\Support\Facades\DB::table('notes')->count())->toBe(1025);
});
PHP
cat >app/tests/Feature/IdsTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('consumes an id on rollback', function () {
    expect(DB::table('notes')->insertGetId(['n'=>1]))->toBe(21);
});
it('keeps the gap in the same process', function () {
    expect(DB::table('notes')->count())->toBe(0);
    expect(DB::table('notes')->insertGetId(['n'=>2]))->toBe(22);
});
PHP
cat >app/tests/Feature/MemoryTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\DB;

it('keeps the in-memory connection', function () {
    expect(DB::connection()->getDatabaseName())->toBe(':memory:');
    expect(DB::table('users')->count())->toBe(0);
});
PHP
cat >app/tests/Feature/CacheTest.php <<'PHP'
<?php

use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\RateLimiter;

it('flushes the same store as the limiter that booted', function () {
    expect(config('cache.default'))->toBe('file');
    expect(Cache::get('at-boot'))->toBe(42);
    RateLimiter::clear('login');
    RateLimiter::hit('login');
    expect(RateLimiter::attempts('login'))->toBe(1);
    Cache::flush();
    expect(RateLimiter::attempts('login'))->toBe(0);
});
PHP
cat >laravel-testing.toml <<TOML
root = "app"
database = "$database"
tests = "translated"
contexts = "translated/contexts.php"
codegen = "llvm"
[translate]
helpers = ["tests/Pest.php"]
[template]
seed = true
[env]
DB_CONNECTION = "mysql"
ALIAS_DB = "$database"
ALIAS_URL_DB = "$(php -r '
    $dsn = getenv("DB_SOCKET") ? "unix_socket=".getenv("DB_SOCKET") : "host=127.0.0.1;port=".getenv("DB_PORT");
    $pdo = new PDO("mysql:$dsn",getenv("DB_USERNAME"),getenv("DB_PASSWORD"));
    echo $pdo->query("select @@lower_case_table_names")->fetchColumn() ? strtoupper($argv[1]) : $argv[1];
' "$database")"
MIGRATIONS_LOG = "$work/runs"
LOCK_NAME = "$(php -r 'echo hash("sha256","laravel-testing/".$argv[1]);' "$database")"
TOML
"$bin" laravel-test suite translate
"$bin" laravel-test suite contexts
check() {
    : >runs
    : >runs.seed
    # Keep order-sensitive cases in declaration order regardless of previous durations.
    echo '{}' >timings.json
    "$bin" laravel-test suite test --timings timings.json --workers "$1" "tests/Feature/$2.php" >log 2>&1 || { cat log; exit 1; }
    if [[ $(wc -l <runs) -ne $3 ]]; then cat log runs; exit 1; fi
}
# A competitor on the same server has no local file lock. It must still stop this run.
php -r '
    $dsn = getenv("DB_SOCKET") ? "unix_socket=".getenv("DB_SOCKET") : "host=127.0.0.1;port=".getenv("DB_PORT");
    $pdo = new PDO("mysql:$dsn",getenv("DB_USERNAME"),getenv("DB_PASSWORD"));
    $name = $pdo->quote(hash("sha256","laravel-testing/".$argv[2]));
    if (!$pdo->query("select get_lock($name,0)")->fetchColumn()) exit(1);
    $owner = $pdo->query("select connection_id()")->fetchColumn();
    $run = proc_open([$argv[1],"laravel-test","suite","test","--workers","4","tests/Feature/CommitTest.php"],
        [1=>["file","conflict","w"],2=>["redirect",1]],$pipes);
    if (!proc_close($run) || !str_contains(preg_replace("~[[:space:]]+~"," ",file_get_contents("conflict")),"another run holds MySQL session $owner")) exit(1);
' "$bin" "$database" || { cat conflict; exit 1; }
[[ ! -e runs ]]
check 1 IdsTest 1
php "$lock_probe" app/vendor/autoload.php mysql "$database"
[[ $(cat runs.seed) == 1:41 ]]
# A seeder dependency outside database/ participates in the mark.
sed -i.bak 's/VALUE = 41/VALUE = 42/' app/app/SeedValue.php
# A file changed in the controller's start second cannot certify a build.
sleep 1
check 1 IdsTest 1
[[ $(cat runs.seed) == 1:42 ]]
check 1 CommitTest 0
[[ ! -s runs.seed ]]
"$bin" laravel-test suite test --workers 1 --timings sequence.json tests/Sequence >log 2>&1 || { cat log; exit 1; }
[[ ! -s runs && $(cat runs.seed) == 1:42 ]]
# Replacing a newly loaded class during the build, even with its old mtime, prevents reuse.
touch runs.touch
echo 'TOUCH_SEED = "1"' >>laravel-testing.toml
check 1 IdsTest 1
rm runs.touch
sleep 1
check 1 IdsTest 1
check 1 IdsTest 0
# Only lower the stored migration duration. Reuse must still verify the digest.
php -r '
    [$path] = glob("app/storage/framework/testing/mysql-*.template");
    [$time,$mark] = explode("\n",file_get_contents($path),2);
    if ((int)$time<=0) exit(1);
    file_put_contents($path,"1\n".$mark);
'
check 4 CommitTest 0
[[ $(grep -c 'longer than migrate:fresh' log) == 1 ]]
check 1 RetryTest 1
grep -q "Database has views" log
# A changed template must invalidate its file even if all the migration sources match.
php -r '
    $dsn = getenv("DB_SOCKET") ? "unix_socket=".getenv("DB_SOCKET") : "host=127.0.0.1;port=".getenv("DB_PORT");
    $pdo = new PDO("mysql:$dsn",getenv("DB_USERNAME"),getenv("DB_PASSWORD"));
    $pdo->exec("insert into ".$argv[1].".notes (n) values (1)");
' "$database"
check 1 CommitTest 1
echo 'BIG_SEED = "1"' >>laravel-testing.toml
check 1 LargeTest 2
check 1 LargeTest 1
grep -q 'Previous build exceeded' log
sed -i.bak '/BIG_SEED/d' laravel-testing.toml
check 1 IdsTest 1
missing_worker() {
    php -r '
        $dsn = getenv("DB_SOCKET") ? "unix_socket=".getenv("DB_SOCKET") : "host=127.0.0.1;port=".getenv("DB_PORT");
        (new PDO("mysql:$dsn",getenv("DB_USERNAME"),getenv("DB_PASSWORD")))->exec("drop database if exists ".$argv[1]."_test_1");
    ' "$database"
    : >callback
}
printf 'CHECK_CALLBACK = "%s/callback"\n' "$work" >>laravel-testing.toml
missing_worker
echo 'WITH_VIEW = "1"' >>laravel-testing.toml
check 1 IdsTest 2
grep -q 'Laravel will migrate' log
[[ $(cat callback) == ${database}_test_1 ]]
echo 'Verified migration counts, commits, rollback gaps and fallback with a view'

sed '/^\[template\]/d; /^seed =/d; /WITH_VIEW/d' laravel-testing.toml >plain.toml
printf 'CACHE_STORE = "file"\nCHECK_CACHE = "1"\n' >>plain.toml
missing_worker
"$bin" laravel-test suite test --config plain.toml --workers 1 tests/Feature/CacheTest.php
[[ $(cat callback) == ${database}_test_1 ]]

# :memory: never becomes a path or a server database.
rm app/database/migrations/2030_01_01_000000_count_runs.php
sed -i.bak -e 's/^database = .*/database = ":memory:"/' -e 's/DB_CONNECTION = "mysql"/DB_CONNECTION = "sqlite"/' laravel-testing.toml
check 1 MemoryTest 0
[[ ! -e app/:memory: && ! -e app/:memory:_test_1 ]]
