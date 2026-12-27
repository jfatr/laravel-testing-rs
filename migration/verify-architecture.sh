#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_AUTOLOAD="${1:?Composer autoloader with phpunit-architecture-test}"
export UNIT_BOOTSTRAP="$dest/context.php"
mkdir -p "$dest/app/Models" "$dest/app/Enums" "$dest/app/Services"
cat > "$dest/app/Services/Worker.php" <<'PHP'
<?php
namespace App\Services;
class Worker {}
PHP
cat > "$dest/app/Enums/Light.php" <<'PHP'
<?php
namespace App\Enums;
enum Light {case On; case Off;}
PHP
cat > "$dest/app/Models/UserModel.php" <<'PHP'
<?php
namespace App\Models;
class UserModel extends \ArrayObject {
    public function fields(): array { return []; }
}
PHP
cat > "$dest/context.php" <<'PHP'
<?php
require getenv('UNIT_AUTOLOAD');
function app_path($path='') { return __DIR__.'/app'.($path ? '/'.$path : ''); }
spl_autoload_register(function($class){
    if (!str_starts_with($class,'App\\')) return;
    $path = app_path().'/'.str_replace('\\','/',substr($class,4)).'.php';
    if (is_file($path)) require $path;
},true,true);
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
arch('inheritance')->expect('App\Models')->toExtend(ArrayObject::class);
arch('only enums')->expect('App\Enums')->enums()->toHaveMethod('cases');
arch('reverse dependency')->expect('App\Services')->not->toBeUsedIn('App\Models');
arch('unused')->expect('App\Services\Worker')->not->toBeUsed()->ignoring('App\Services');
arch('dependencies')->expect('App\Models')->not->toUse('App\Services');
test('local dependencies',function() {
    $blocked = [App\Services\Worker::class];
    expect(App\Models\UserModel::class)->not->toUse($blocked);
});
arch('name')->expect('App\Models')->classes()->toHaveSuffix('Model');
arch('fields')->expect('App\Models')->classes()->extending(ArrayObject::class)->toHaveMethod('fields');
arch('enum')->expect('App\Enums')->toBeEnums();
arch('interface')->expect('App\Models')->classes()->toImplement('ArrayAccess');
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out"
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
sed 's/public function fields()/public function changed(\\App\\Services\\Worker $worker)/' "$dest/app/Models/UserModel.php" > "$dest/change"
mv "$dest/change" "$dest/app/Models/UserModel.php"
if "$dest/out/run" > "$dest/negative" 2>&1; then exit 1; fi
grep -q '5 passed; 5 failed' "$dest/negative"
grep -q 'toUse' "$dest/negative"
grep -q 'toHaveMethod' "$dest/negative"
cat > "$dest/scan.php" <<'PHP'
<?php
function base_path(string $path=''): string { return __DIR__.'/'.$path; }
function app_path(): string { return base_path('app'); }
PHP
cat > "$dest/ScanTest.php" <<'PHP'
<?php
test('scan PHP source',function(){
    $pattern = 'class Worker';
    $matches = shell_exec('grep -rlE '.escapeshellarg($pattern)." --include='*.php' app/ 2>/dev/null");
    expect(trim($matches))->toContain('Services/Worker.php');
    $empty = shell_exec(sprintf('grep -rln %s %s --include="*.php" 2>/dev/null',
        escapeshellarg('notInSources'),escapeshellarg(app_path())));
    expect($empty)->toBeNull();
});
PHP
php migration/unit.php "$dest/ScanTest.php" "$dest/scan"
rustc --edition 2021 --test -Dwarnings "$dest/scan/tests.rs" -o "$dest/scan/run"
UNIT_BOOTSTRAP="$dest/scan.php" "$dest/scan/run"
sed "s/grep -rlE /grep -r /" "$dest/ScanTest.php" > "$dest/OtherTest.php"
if php migration/unit.php "$dest/OtherTest.php" "$dest/other"; then exit 1; fi
test ! -e "$dest/other/tests.rs"

mkdir "$dest/presets"
cat > "$dest/presets/Php.php" <<'PHP'
<?php
namespace Pest\ArchPresets;
final class Php {
    public function execute(): void {
        $this->expectations[] = expect(['var_dump','print'])->not->toBeUsed();
    }
}
PHP
cat > "$dest/presets/Laravel.php" <<'PHP'
<?php
namespace Pest\ArchPresets;
final class Laravel {
    public function execute(): void {
        $this->expectations[] = expect('App\Models')->classes()->toExtend('ArrayObject');
        $this->expectations[] = expect('App\Models')->toHaveMethod('changed');
        $this->expectations[] = expect('App\Enums')->toBeEnums();
        $this->expectations[] = expect('App\Models')->not->toHavePublicMethodsBesides(['changed']);
    }
}
PHP
cat > "$dest/PresetsTest.php" <<'PHP'
<?php
arch('php')->preset()->php();
arch('laravel')->preset()->laravel();
arch('all')->expect('App')->not->toUse('var_dump');
PHP
php migration/unit.php "$dest/PresetsTest.php" "$dest/preset" --sources="$dest/presets"
rustc --edition 2021 --test -Dwarnings "$dest/preset/tests.rs" -o "$dest/preset/run"
"$dest/preset/run"
sed 's/class Worker {}/class Worker { public function debug() { var_dump(1); } }/' "$dest/app/Services/Worker.php" > "$dest/change"
mv "$dest/change" "$dest/app/Services/Worker.php"
if "$dest/preset/run" > "$dest/preset-negative" 2>&1; then exit 1; fi
grep -q '1 passed; 2 failed' "$dest/preset-negative"
mkdir -p "$dest/tests/Rules"
cat >> "$dest/context.php" <<'PHP'
require __DIR__.'/inspector.php';
PHP
cat > "$dest/inspector.php" <<'PHP'
<?php
namespace Tests\Support;
final class SourceInspector {
    public static function modelClassesUnder(string $path): array {
        return [\App\Models\UserModel::class,\App\Models\SkipModel::class];
    }
}
PHP
cat > "$dest/app/Models/SkipModel.php" <<'PHP'
<?php
namespace App\Models;
class SkipModel extends \ArrayIterator {}
PHP
cat > "$dest/app/Models/UserModel.php" <<'PHP'
<?php
namespace App\Models;
trait Sample {}
trait Nested { use Sample; }
class BaseModel { use Nested; }
class UserModel extends BaseModel {}
PHP
cat > "$dest/tests/Rules/ModelTest.php" <<'PHP'
<?php
use Tests\Support\SourceInspector;
$models=SourceInspector::modelClassesUnder(dirname(__DIR__,2).'/app/Models');
$skip=array_values(array_filter($models,fn(string $name):bool=>is_subclass_of($name,ArrayIterator::class)));
arch('inherited')->expect('App\Models')->toUseTrait(App\Models\Sample::class)->ignoring([...$skip]);
PHP
php migration/unit.php "$dest/tests/Rules/ModelTest.php" "$dest/models" || { cat "$dest/models/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/models/tests.rs" -o "$dest/models/run"
"$dest/models/run"
sed 's/use Nested;//' "$dest/app/Models/UserModel.php" > "$dest/change"
mv "$dest/change" "$dest/app/Models/UserModel.php"
if "$dest/models/run" > "$dest/missing" 2>&1; then exit 1; fi
grep -q 'toUseTrait' "$dest/missing"

# The rules that look at one symbol: every one holds for Good and fails for Bad.
rm -rf -- "$dest/app"
mkdir -p "$dest/app"/{Good/Contracts,Good/Kinds,Bad/Contracts,Bad/Kinds,Mixed}
echo '<?php declare(strict_types=1); namespace App\Good; final readonly class One { public function __construct() {} /** Documented. */ public function run(): void {} }' > "$dest/app/Good/One.php"
echo '<?php namespace App\Bad; abstract class One extends \ArrayObject { public $loose; public function run(): void {} }' > "$dest/app/Bad/One.php"
echo '<?php namespace App\Good\Contracts; interface Shape {}' > "$dest/app/Good/Contracts/Shape.php"
echo '<?php namespace App\Bad\Contracts; class Shape {}' > "$dest/app/Bad/Contracts/Shape.php"
echo '<?php namespace App\Good\Kinds; trait Named {}' > "$dest/app/Good/Kinds/Named.php"
echo '<?php namespace App\Bad\Kinds; class Named {}' > "$dest/app/Bad/Kinds/Named.php"
echo '<?php namespace App\Mixed; final class Closed {}' > "$dest/app/Mixed/Closed.php"
echo '<?php namespace App\Mixed; class Open extends \ArrayObject {}' > "$dest/app/Mixed/Open.php"
rules() {
    cat <<PHP
<?php
arch('strict')->expect('App\\$1\\One')->toUseStrictTypes();
arch('final')->expect('App\\$1\\One')->toBeFinal();
arch('readonly')->expect('App\\$1\\One')->toBeReadonly();
arch('not abstract')->expect('App\\$1\\One')->not->toBeAbstract();
arch('alone')->expect('App\\$1\\One')->toExtendNothing();
arch('constructor')->expect('App\\$1\\One')->classes()->toHaveConstructor()->toImplementNothing();
arch('interfaces')->expect('App\\$1\\Contracts')->toBeInterfaces();
arch('traits')->expect('App\\$1\\Kinds')->toBeTraits();
arch('body',function () { expect(is_dir(app_path('$1')) && '$1'==='Good')->toBeTrue(); });
PHP
}
rules Good > "$dest/GoodTest.php"
rules Bad > "$dest/BadTest.php"
# What is ignored is of the rule before it: Open is not final, and also extends something.
cat > "$dest/MixedTest.php" <<'PHP'
<?php
arch('both')->expect('App\Mixed')->toBeFinal()->ignoring('App\Mixed\Open')->toExtendNothing()->ignoring('App\Mixed\Open');
arch('first')->expect('App\Mixed')->toBeFinal()->ignoring('App\Mixed\Open')->toExtendNothing();
arch()->preset()->php();
PHP
for name in Good Bad Mixed; do
    php migration/unit.php "$dest/${name}Test.php" "$dest/$name" --sources="$(dirname "$UNIT_AUTOLOAD")/pestphp/pest/src/ArchPresets" || { cat "$dest/$name/report.json"; exit 1; }
    rustc --edition 2021 --test -Dwarnings "$dest/$name/tests.rs" -o "$dest/$name/run"
    "$dest/$name/run" > "$dest/$name/log" 2>&1 || true
done
grep -q '9 passed; 0 failed' "$dest/Good/log" || { cat "$dest/Good/log"; exit 1; }
grep -q '0 passed; 9 failed' "$dest/Bad/log" || { cat "$dest/Bad/log"; exit 1; }
grep -q '2 passed; 1 failed' "$dest/Mixed/log" || { cat "$dest/Mixed/log"; exit 1; }
grep -q 'App.Mixed.Open: toExtendNothing' "$dest/Mixed/log"
python3 -c 'import json,sys; assert json.load(open(sys.argv[1]))["cases"][2]["name"]=="preset  → php ", "name of a preset"' "$dest/Mixed/report.json"
