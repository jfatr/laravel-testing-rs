#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_AUTOLOAD="${1:?autoload.php with Guzzle}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
namespace mikehaertl\pdftk;
final class DataFields {
    public function __toArray(): array { return [['FieldName'=>'example']]; }
}
final class Pdf {
    public function getDataFields(): DataFields { return new DataFields; }
    public function __construct(private string $path) {}
    public function getData(): array { return ['size'=>filesize($this->path)]; }
    public function compress(bool $flag): self {
        if ($flag) throw new \LogicException;
        return $this;
    }
    public function saveAs(string $path): bool { return copy($this->path,$path); }
}
namespace App;
require getenv('UNIT_AUTOLOAD');
final class Sample {
    private string $name = 'bound';
    private function label(string $suffix): string { return $this->name.$suffix; }
    public function __invoke(): int { return 7; }
    public function pair(array &$a,array &$b): void { $a['key'] = 1; $b[] = 2; }
    public function update(array &$values): void { $values[] = 9; }
    private function configureList(array &$values): void { $values[] = 11; }
    private function configureFail(array &$values): void { $values[] = 12; throw new \RuntimeException('failed'); }
}
return new \stdClass;
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Sample;
use mikehaertl\pdftk\Pdf;
use GuzzleHttp\{HandlerStack,Middleware,Client};
use GuzzleHttp\Handler\MockHandler;
use GuzzleHttp\Psr7\Response;
function transport(array &$requests = []): Client {
    $stack = HandlerStack::create(new MockHandler([new Response(201)]));
    $stack->push(Middleware::history($requests));
    return new Client(['handler'=>$stack]);
}
test('captures history',function(){
    $sent = [];
    $client = transport($sent);
    expect($sent)->toBeEmpty();
    $client->get('https://example.invalid');
    expect($sent)->toHaveCount(1)->and($sent[0]['response']->getStatusCode())->toBe(201);
    expect(transport()->get('https://example.invalid')->getStatusCode())->toBe(201);
});
function appendValue(array &$items): void { $items[] = 3; }
test('a conditional removal updates the selected list only',function(bool $csv) {
    $rows = [1,2,3];
    $first = $csv ? [] : array_shift($rows);
    expect($first)->toBe($csv ? [] : 1);
    expect($rows)->toBe($csv ? [1,2,3] : [2,3]);
    $next = $csv ? array_pop($rows) : array_shift($rows);
    expect($next)->toBe($csv ? 3 : 2);
    expect($rows)->toBe($csv ? [1,2] : [3]);
})->with([[true],[false]]);
test('mutations',function(){
    $src = tempnam(sys_get_temp_dir(),'test_src');
    $dest = tempnam(sys_get_temp_dir(),'test_out');
    file_put_contents($src,'demo');
    $fields = (new Pdf($src))->getDataFields();
    expect($fields->__toArray()[0]['FieldName'])->toBe('example');
    expect((new Pdf($src))->getData()['size'])->toBe(4);
    (new Pdf($src))->compress(false)->saveAs($dest);
    expect(file_get_contents($dest))->toBe('demo');
    $list = [1,2];
    appendValue($list);
    expect(array_shift($list))->toBe(1);
    expect(array_pop($list))->toBe(3);
    expect(array_push($list,4))->toBe(2);
    $object = new Sample;
    $method = (new ReflectionClass(Sample::class))->getMethod('update');
    $method->invokeArgs($object,[&$list]);
    expect($list)->toBe([2,4,9]);
    $a = [];
    $b = [];
    $key = 'key';
    $pair = (new ReflectionClass(Sample::class))->getMethod('pair');
    $pair->invokeArgs($object,[&$a,&$b]);
    expect($a)->toHaveKeys([$key])->and($b)->toBe([2]);
    $i = 1;
    expect($i++)->toBe(1)->and($i)->toBe(2);
    expect((new Sample)())->toBe(7);
    $reader = Closure::bind(fn(string $suffix):string=>$this->label($suffix),$object,Sample::class);
    expect($reader('!'))->toBe('bound!');
    Closure::bind(function(string $name): void { $this->name = $name; },$object,Sample::class)('written');
    expect($reader('?'))->toBe('written?');
    Closure::bind(function(string $name): void { $this->name = $name; },$object,Sample::class)('bound');
    expect(Closure::bind(fn():string=>$this->name,$object,Sample::class)())->toBe('bound');
});
function configureRecord(string $method,array &$items): void {
    $mutator = function(string $action,array &$data): void { $this->{$action}($data); };
    Closure::bind($mutator,new Sample,Sample::class)($method,$items);
}
function configured(): array {
    $items = [];
    $mutator = function(array &$data): void { $this->configureList($data); };
    Closure::bind($mutator,new Sample,Sample::class)($items);
    return $items;
}
test('bound array mutations',function(){
    $items = configured();
    expect($items)->toBe([11]);
    configureRecord('configureList',$items);
    expect($items)->toBe([11,11]);
    expect(fn()=>configureRecord('configureFail',$items))->toThrow(RuntimeException::class,'failed');
    expect($items)->toBe([11,11]);
});
test('lazy memoization',function(){
    $cache = [];
    $take = function (string $key,int $value) use (&$cache): int {
        return $cache[$key] ??= $value;
    };
    expect(empty($cache['k']))->toBeTrue();
    expect($take('k',0))->toBe(0);
    expect($take('k',1))->toBe(0);
    expect($cache)->toBe(['k'=>0]);
});
test('lazy memoization keeps PHP keys',function(){
    $cache = null;
    $take = function ($key,$value) use (&$cache) { return $cache[$key] ??= $value; };
    expect($take(5,'int'))->toBe('int');
    expect($take('5','again'))->toBe('int');
    expect($take('08','text'))->toBe('text');
    expect($take('nil',null))->toBeNull();
    expect($take('nil','now'))->toBe('now');
    expect($cache)->toBe([5=>'int','08'=>'text','nil'=>'now']);
    $text = 'a';
    $put = function ($key,$value) use (&$text) { return $text[$key] ??= $value; };
    expect($put(1,'b'))->toBe('b');
    expect($text)->toBe('ab');
});
test('named data',function(array $values){
    expect($values)->toBe(['x','x','y']);
})->with(['spread'=>[[...array_fill(0,2,'x'),'y']]]);
test('try writes',function(){
    $out = [];
    try {
        foreach ([[1,2]] as $row) {
            foreach ($row as $item) { $out[] = $item; }
        }
    } finally { expect(true)->toBeTrue(); }
    expect($out)->toBe([1,2]);
});
test('local cleanup',function(){
    expect((new Sample)())->toBe(7);
})->after(function(): void {
    expect((new Sample)())->toBe(7);
});
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out" || { cat "$dest/out/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
cat > "$dest/TemporaryTest.php" <<'PHP'
<?php
class_exists(App\Sample::class);
function makeFixture(): string {
    $path = sys_get_temp_dir().'/example.txt';
    file_put_contents($path,'fixture');
    chmod($path,0600);
    $GLOBALS['demoBinaries'][] = $path;
    return $path;
}
beforeEach(function(){
    $this->originalEnv = $_ENV;
    $_ENV['UNIT_ISOLATED_EXAMPLE'] = 'sample';
    $_ENV['UNIT_FIXTURE_TOKEN'] = 'fictional';
    $this->original = ini_get('default_socket_timeout');
});
afterEach(function(){
    global $demoBinaries;
    expect($demoBinaries)->toHaveCount(1);
    foreach ($GLOBALS['demoBinaries'] ?? [] as $path) { unlink($path); }
    $GLOBALS['demoBinaries'] = [];
    $_ENV = $this->originalEnv;
    ini_set('default_socket_timeout',$this->original);
});
foreach (['first','second'] as $label) {
    test("fixture {$label}",function() use ($label) {
        expect($label)->not->toBeEmpty();
        expect(file_get_contents(makeFixture()))->toBe('fixture');
        ini_set('default_socket_timeout','7');
        expect(ini_get('default_socket_timeout'))->toBe('7');
    });
}
PHP
php migration/unit.php "$dest/TemporaryTest.php" "$dest/temp" || { cat "$dest/temp/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/temp/tests.rs" -o "$dest/temp/run"
"$dest/temp/run"
cat > "$dest/CounterTest.php" <<'PHP'
<?php
beforeEach(function(){
    $this->count = 0;
    $counter = &$this->count;
    $this->increment = function() use (&$counter) {
        $counter++;
        return $counter;
    };
});
test('retains the owner',function(){
    expect(($this->increment)())->toBe(1);
    expect(($this->increment)())->toBe(2);
    expect($this->count)->toBe(2);
});
test('throwing callback',function(){
    $throws = function(): never { throw new RuntimeException('rejected'); };
    expect(fn() => $throws())->toThrow(RuntimeException::class,'rejected');
});
test('availability',function(){
    exec('command -v pdftk 2>/dev/null && command -v gs 2>/dev/null', $output, $status);
    expect(in_array($status,[0,1],true))->toBeTrue();
});
PHP
php migration/unit.php "$dest/CounterTest.php" "$dest/counter" --preserve-inactive || { cat "$dest/counter/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/counter/tests.rs" -o "$dest/counter/run"
"$dest/counter/run"
export ORIGINAL_BASE="$dest/original"
mkdir -p "$ORIGINAL_BASE/tests/Support/Fixtures/Reports"
printf 'preserve' > "$ORIGINAL_BASE/tests/Support/Fixtures/Reports/tmp-report-original"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
require getenv('UNIT_AUTOLOAD');
$app = new Illuminate\Foundation\Application(getenv('ORIGINAL_BASE'));
$app['env'] = 'testing';
register_shutdown_function(static function() use ($app) {
    if ($app['env'] !== 'testing') exit(2);
});
return new stdClass;
PHP
cat > "$dest/ReportTest.php" <<'PHP'
<?php
use Illuminate\Support\Str;
const REPORT_PREFIX = 'tmp-report-';
function testInbox(): string {
    static $path = null;
    return $path ??= storage_path('app/inbox-test-'.Str::uuid()->toString());
}
beforeEach(function(){
    if (true) { return; }
    $this->markTestSkipped('unavailable');
});
afterEach(function(){
    foreach(glob(base_path('tests/Support/Fixtures/Reports/'.REPORT_PREFIX.'*')) ?: [] as $path){
        @unlink($path);
    }
});
test('isolated reports',function(){
    expect(env('TEST_TOKEN','0'))->toBe('17');
    sleep(0);
    $zone = date_default_timezone_get();
    date_default_timezone_set('Pacific/Auckland');
    expect(date_default_timezone_get())->toBe('Pacific/Auckland');
    date_default_timezone_set($zone);
    $locale = setlocale(LC_NUMERIC,'0');
    expect(setlocale(LC_NUMERIC,'C'))->toBe('C');
    setlocale(LC_NUMERIC,$locale);
    $label = app()['env'];
    app()['env'] = 'staging';
    expect(app()['env'])->toBe('staging');
    app()['env'] = $label;
    expect(app()['env'])->toBe('testing');
    app()['env'] = 'production';
    $file = base_path('tests/Support/Fixtures/Reports/'.REPORT_PREFIX.'new');
    expect(glob(base_path('tests/Support/Fixtures/Reports/*.txt')))->toBe([]);
    file_put_contents($file,'demo');
    expect(glob(base_path('tests/Support/Fixtures/Reports/'.REPORT_PREFIX.'*')))->toBe([$file]);
    mkdir(testInbox(),0700);
    file_put_contents(testInbox().'/message','mail');
    expect(array_map(unlink(...),glob(testInbox().'/*') ?: []))->toBe([true]);
    rmdir(testInbox());
    $caught = null;
    try { throw new RuntimeException('sample'); } catch (RuntimeException $caught) {}
    expect($caught->getMessage())->toBe('sample');
});
PHP
php migration/unit.php "$dest/ReportTest.php" "$dest/reports" --preserve-inactive || { cat "$dest/reports/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/reports/tests.rs" -o "$dest/reports/run"
TEST_TOKEN=17 "$dest/reports/run"
test "$(cat "$ORIGINAL_BASE/tests/Support/Fixtures/Reports/tmp-report-original")" = preserve
test ! -e "$ORIGINAL_BASE/tests/Support/Fixtures/Reports/tmp-report-new"

mkdir "$dest/objects"
cat > "$dest/objects/Label.php" <<'PHP'
<?php
namespace App\Data;
final class Label {
    public function __construct(public string $value) {}
    public static function sample(): self { return new self('test'); }
}
PHP
cat > "$dest/EnvTest.php" <<'PHP'
<?php
use App\Data\Label;
$original = ['USER'=>getenv('USER')];
afterEach(function() use ($original) {
    foreach ($original as $key=>$value) putenv($value===false ? $key : "{$key}={$value}");
    expect(getenv('USER'))->toBe('before');
});
test('captured environment',function(Label $label){
    putenv('USER=changed');
    expect(getenv('USER'))->toBe('changed');
    expect($label->value)->toBe('test');
})->with(['constructor'=>[new Label('test')],'factory'=>[Label::sample()]]);
PHP
php migration/unit.php "$dest/EnvTest.php" "$dest/env" --sources="$dest/objects" || { cat "$dest/env/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/env/tests.rs" -o "$dest/env/run"
USER=before UNIT_BOOTSTRAP="$dest/objects/Label.php" "$dest/env/run"

mkdir -p "$dest/resources/inputs" "$dest/framework/testing/disks/example"
printf '%s\n' "<?php declare(strict_types=1); return ['label'=>'example'];" > "$dest/resources/inputs/sample.defaults.php"
echo test > "$dest/framework/testing/disks/example/item"
cat > "$dest/disk-context.php" <<'PHP'
<?php
namespace Illuminate\Support\Facades {
    final class Storage {
        public static function fake(string $disk): void {}
        public static function path(string $name): string { return \storage_path('framework/testing/disks/example/'.$name); }
    }
}
namespace {
    require getenv('UNIT_AUTOLOAD');
    function resource_path(): string { return __DIR__.'/resources'; }
    function storage_path($name): string { return __DIR__.'/'.$name; }
}
PHP
cat > "$dest/DiskTest.php" <<'PHP'
<?php
test('local data',function(){
    Storage::fake('example');
    $name = 'sample';
    $values = require resource_path("inputs/{$name}.defaults.php");
    expect($values)->toBe(['label'=>'example']);
    $file = Storage::path('item');
    unlink($file);
    expect(is_file($file))->toBeFalse();
});
PHP
php migration/unit.php "$dest/DiskTest.php" "$dest/disk"
rustc --edition 2021 --test -Dwarnings "$dest/disk/tests.rs" -o "$dest/disk/run"
UNIT_BOOTSTRAP="$dest/disk-context.php" "$dest/disk/run"
test ! -e "$dest/framework/testing/disks/example/item"
