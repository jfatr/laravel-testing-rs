#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_AUTOLOAD="${1:?Supply Composer autoload with Laravel, Octane and Faker}"
export UNIT_LARAVEL_ROOT="$dest" UNIT_OCTANE_CONTEXT="$dest/context.php"
export UNIT_BOOTSTRAP="$dest/boot.php" APP_ENV=testing
mkdir -p "$dest"/{bootstrap/cache,vendor,storage/logs,config}
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
cat > "$dest/vendor/autoload.php" <<'PHP'
<?php
require getenv('UNIT_AUTOLOAD');
require __DIR__.'/../model.php';
PHP
cat > "$dest/model.php" <<'PHP'
<?php
namespace App\Models;
class User extends \Illuminate\Database\Eloquent\Model {
    use \Illuminate\Database\Eloquent\Factories\HasFactory;
    public $timestamps = false;
    protected static function newFactory() { return UserFactory::new(); }
}
class UserFactory extends \Illuminate\Database\Eloquent\Factories\Factory {
    protected $model = User::class;
    public function configure(): static {
        return $this->afterCreating(static function () {
            if (is_file(__DIR__.'/fail-once')) {
                unlink(__DIR__.'/fail-once');
                throw new \RuntimeException('private fixture diagnostic');
            }
        });
    }
    public function definition(): array { return ['name'=>'fixture']; }
}
PHP
cat > "$dest/bootstrap/app.php" <<'PHP'
<?php
return Illuminate\Foundation\Application::configure(basePath:dirname(__DIR__))->create();
PHP
cat > "$dest/config/database.php" <<'PHP'
<?php
return ['default'=>'memory','connections'=>['memory'=>['driver'=>'sqlite','database'=>':memory:']]];
PHP
cat > "$dest/context.php" <<'PHP'
<?php
return static function ($app) {
    $db = $app['db']->connection();
    if ($db->getDatabaseName()!==':memory:') throw new LogicException('Expected an in-memory database');
    if (!$db->getSchemaBuilder()->hasTable('users')) {
        $db->statement('create table users (id integer primary key, name text)');
    }
    if ($db->transactionLevel() || $db->table('users')->count()) throw new LogicException('State leaked');
    file_put_contents(__DIR__.'/sessions',getmypid().'/'.spl_object_id($db)."\n",FILE_APPEND|LOCK_EX);
    return new stdClass;
};
PHP
cat > "$dest/boot.php" <<'PHP'
<?php
require __DIR__.'/vendor/autoload.php';
$app = require __DIR__.'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
return (require __DIR__.'/context.php')($app);
PHP
cargo test --locked --example unit --no-run --message-format=json > "$dest/build"
binary=$(php -r '
while ($line=fgets(STDIN)) {
    $event=json_decode($line,true);
    if (($event["target"]["name"] ?? null)==="unit" && isset($event["executable"])) echo $event["executable"];
}' < "$dest/build")
test -x "$binary"
"$binary" --test-threads=1
runner=(php migration/octane.php migration/unit/octane-bootstrap.php)
"${runner[@]}" 2 --manual "$binary"
: > "$dest/sessions"
"${runner[@]}" 1 --manual --reuse "$binary"
test "$(wc -l < "$dest/sessions")" -eq 2
test "$(sort -u "$dest/sessions" | wc -l)" -eq 1
echo 'Verified two independent factory tests on one Octane process and SQLite connection'
# The first factory inserts a row and then fails. The following test must still
# start with no rows, even when reusing the failed case's PHP connection.
: > "$dest/sessions"
touch "$dest/fail-once"
if "${runner[@]}" 1 --manual --reuse "$binary" > "$dest/failure" 2>&1; then exit 1; fi
grep -q '1 passed; 1 failed' "$dest/failure"
grep -q 'Factory for' "$dest/failure"
if grep -q 'private fixture diagnostic' "$dest/failure"; then exit 1; fi
test ! -e "$dest/fail-once"
test "$(wc -l < "$dest/sessions")" -eq 2
test "$(sort -u "$dest/sessions" | wc -l)" -eq 1
echo 'Verified rollback after a factory hook throws'
