#!/usr/bin/env bash
# Use an installed Laravel application with Pennant, without loading its configuration.
set -euo pipefail
cd "$(dirname "$0")/.."
export FLAG_VENDOR="$(cd "${1:?path to Laravel application}/vendor" && pwd)/autoload.php"
test -f "$FLAG_VENDOR"
d=$(mktemp -d)
export BRIDGE_PATH="$PWD/php/src/Bridge.php"
mkdir -p "$d/driver"
ln -sf "$(command -v node)" "$d/driver/node"
test -e "$d/driver/package" || ln -s "$PWD/baseline/node_modules/playwright-core" "$d/driver/package"
cat > "$d/flag.php" <<'PHP'
<?php
use Laravel\Pennant\Feature;
use App\FeatureFlags\TestFlag;
it('enables flag',function(){
    Feature::define(TestFlag::class,fn (): bool => true);
    expect(Feature::for(null)->active(TestFlag::class))->toBeTrue();
    visit('/')->assertSee('enabled');
});
it('disables flag',function(){
    Feature::define(TestFlag::class,fn (): bool => false);
    expect(Feature::for(null)->active(TestFlag::class))->toBeFalse();
    visit('/')->assertSee('disabled');
});
PHP
cat > "$d/boot.php" <<'PHP'
<?php
require getenv('FLAG_VENDOR');
$app = new Illuminate\Foundation\Application(__DIR__);
$app->instance('env','testing');
$app->instance('config',new Illuminate\Config\Repository(['mail'=>['default'=>'array'],'queue'=>['default'=>'sync'],'pennant'=>['default'=>'array']]));
$app->register(Illuminate\Mail\MailServiceProvider::class);
$app->register(Illuminate\Queue\QueueServiceProvider::class);
$app->register(Laravel\Pennant\PennantServiceProvider::class);
Illuminate\Support\Facades\Facade::setFacadeApplication($app);
if (PHP_SAPI==='cli-server') {
    require getenv('BRIDGE_PATH');
    TestingBridge\Bridge::install($app);
    echo Laravel\Pennant\Feature::for(null)->active(App\FeatureFlags\TestFlag::class) ? 'enabled' : 'disabled';
}
return new stdClass;
PHP
printf '[testing]\nbackend="php"\nworkers=1\n[php]\npath="%s"\nrouter="%s"\n' "$d" "$d/boot.php" > "$d/config.toml"
export PLAYWRIGHT_DRIVER_PATH="$d/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 UNIT_BOOTSTRAP="$d/boot.php" LARAVEL_TEST_CONFIG="$d/config.toml"
name=browser_flag_$$
test ! -e "tests/$name.rs" && test ! -e "tests/$name.rs.json"
cleanup() {
    python3 - "$name" "$d" <<'PY'
from pathlib import Path
import shutil
import sys
for ext in (".rs", ".rs.json"):
    Path("tests", sys.argv[1] + ext).unlink(missing_ok=True)
shutil.rmtree(sys.argv[2])
PY
}
trap cleanup EXIT
php migration/browser/migrate.php "$d/flag.php" "tests/$name.rs"
cargo test --locked --test "$name" -- --test-threads=1
