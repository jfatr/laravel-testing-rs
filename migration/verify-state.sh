#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_AUTOLOAD="${1:?autoload.php with Guzzle}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
namespace App;
require getenv('UNIT_AUTOLOAD');
final class Sample {
    private string $name = 'bound';
    public function __invoke(): int { return 7; }
    public function update(array &$values): void { $values[] = 9; }
}
return new \stdClass;
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Sample;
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
test('mutations',function(){
    $list = [1,2];
    appendValue($list);
    expect(array_shift($list))->toBe(1);
    expect(array_pop($list))->toBe(3);
    expect(array_push($list,4))->toBe(2);
    $object = new Sample;
    $method = (new ReflectionClass(Sample::class))->getMethod('update');
    $method->invokeArgs($object,[&$list]);
    expect($list)->toBe([2,4,9]);
    $i = 1;
    expect($i++)->toBe(1)->and($i)->toBe(2);
    expect((new Sample)())->toBe(7);
    expect(Closure::bind(fn():string=>$this->name,$object,Sample::class)())->toBe('bound');
});
test('try writes',function(){
    $out = [];
    try {
        foreach ([[1,2]] as $row) {
            foreach ($row as $item) { $out[] = $item; }
        }
    } finally { expect(true)->toBeTrue(); }
    expect($out)->toBe([1,2]);
});
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out" || { cat "$dest/out/report.json"; exit 1; }
rustc --edition 2021 --test -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
cat > "$dest/TemporaryTest.php" <<'PHP'
<?php
class_exists(App\Sample::class);
function makeFixture(): string {
    global $demoFakeBinaries;
    $path = sys_get_temp_dir().'/example.txt';
    file_put_contents($path,'fixture');
    chmod($path,0600);
    $demoFakeBinaries[] = $path;
    return $path;
}
beforeEach(function(){
    $this->originalEnv = $_ENV;
    $_ENV['UNIT_ISOLATED_EXAMPLE'] = 'sample';
    $this->original = ini_get('default_socket_timeout');
});
afterEach(function(){
    global $demoFakeBinaries;
    expect($demoFakeBinaries)->toHaveCount(1);
    foreach ($demoFakeBinaries ?? [] as $path) { unlink($path); }
    $demoFakeBinaries = [];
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
