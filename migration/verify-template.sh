#!/usr/bin/env bash
# Run a Pest suite with [template] on PostgreSQL and count its migrations: the first case of a worker
# uses the copy of the template as it is, and Laravel migrates whenever that is not the same.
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
cat > app/tests/Pest.php <<'PHP'
<?php

use Illuminate\Foundation\Testing\LazilyRefreshDatabase;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(Tests\TestCase::class, RefreshDatabase::class)->in('Feature/Plain', 'Feature/Mixed/SecondTest.php', 'Feature/Later');
uses(Tests\TestCase::class, LazilyRefreshDatabase::class)->in('Feature/Lazy');
uses(Tests\SeededTestCase::class, RefreshDatabase::class)->in('Feature/Seeded');
uses(Tests\CustomTestCase::class)->in('Feature/Custom');
uses(Tests\TestCase::class)->in('Feature/Mixed/FirstTest.php', 'Feature/Own');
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
counts Plain/PlainTest.php ''
counts Lazy/LazyTest.php ''
counts Seeded/SeededTest.php "'Seeded'"
counts Custom/CustomTest.php "'Custom'"
counts Mixed/SecondTest.php ''
counts Later/LaterTest.php ''
# These cases have no transaction: their rows stay in the worker's database.
for file in Mixed/FirstTest Own/OwnTest; do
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

config() {
    cat > "$1.toml" <<TOML
root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "$1_testing"
codegen = "llvm"

[translate]
helpers = ["tests/Pest.php"]

[template]
$2

[[fresh]]
file = "tests/Feature/Own/OwnTest.php"

[env]
DB_CONNECTION = "pgsql"
MIGRATIONS_LOG = "$work/$1.migrations"
TOML
}
config plain ''
config seeded 'seed = true'
"$bin" laravel-test suite translate --config plain.toml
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
echo 'Verified that Laravel migrates when the test case builds another database'
# A case that commits, in the same process and in one that ran before.
expect plain 1 --workers 1 tests/Feature/Mixed
# The second run knows the durations, so the case that commits, the longest, goes first.
"$bin" laravel-test suite test --config plain.toml --workers 1 tests/Feature/Own tests/Feature/Later > run.log 2>&1 || { cat run.log; exit 1; }
expect plain 1 --workers 1 tests/Feature/Own tests/Feature/Later
[[ $(grep -m1 '^test result' run.log) == *' 1 passed'* ]] || { cat run.log; exit 1; }
echo 'Verified that the rows a case commits do not reach the next process or test case'
