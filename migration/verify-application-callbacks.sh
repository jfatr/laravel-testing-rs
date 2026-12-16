#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir "$dest/support"
cat > "$dest/support/Spy.php" <<'PHP'
<?php
namespace Tests\Support;
final class Spy {
    public static array $values=[];
}
PHP
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
require __DIR__.'/support/Spy.php';
class Recorder {
    protected function add(array &$target): int {$target[]=13;return count($target);}
}
class Calculator {
    private function append(int $n,array &$out): int {$out[]=$n;return count($out);}
    private function add(int $n): int {return $n+1;}
    private static function plus(int $n,int $offset): int {return $n+$offset;}
    public function shouldContinue(int $n): bool {return $n>0;}
    public function assertWithinPeriod(int $n): void {
        if ($n<0) throw new \LogicException('negative');
    }
}
return new \stdClass;
PHP
cat > "$dest/Helpers.php" <<'PHP'
<?php
function nextItem(int $value): int {return $value+1;}
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Calculator;
use Tests\Support\Spy;
require_once __DIR__.'/Helpers.php';
$numbers=[3,4];
beforeEach(function() use ($numbers){ $this->numbers=$numbers; });
$increment=function(int $n){ return nextItem($n); };
$twice=function(int $n) use ($increment){ return $increment($increment($n)); };
test('hook inputs and captured functions',function() use ($twice){
    expect($twice($this->numbers[1]))->toBe(6);
});
function sampleEntries(?string $add=null): array {
    static $list=[];
    if ($add!==null) {
        $list[]=$add;
        return $list;
    }
    $output=$list;
    $list=[];
    return $output;
}
$first=[4=>'a','source'=>'old'];
$merged=array_merge($first,[8=>'b','source'=>'new']);
test('merged fixtures',function() use ($merged){
    expect($merged)->toBe(['a','source'=>'new','b']);
});
test('local history',function(){
    sampleEntries('alpha');
    sampleEntries('beta');
    expect(sampleEntries())->toBe(['alpha','beta']);
    expect(sampleEntries())->toBe([]);
});
test('delayed output',function(){
    $this->register=function(array &$items){
        return function() use (&$items){ $items[]=9; };
    };
    $items=[1];
    $later=($this->register)($items);
    expect($items)->toBe([1]);
    $later();
    expect($items)->toBe([1,9]);
    $items=[2];
    $later();
    expect($items)->toBe([2,9]);
});
function callPrivate(Calculator $service,string $method,array $args): mixed {
    $ref=new ReflectionMethod(Calculator::class,$method);
    $ref->setAccessible(true);
    return $ref->invokeArgs($service,$args);
}
test('reference forwarding',function(){
    $service=new Calculator;
    $items=[];
    $size=callPrivate($service,'append',[12,&$items]);
    expect($size)->toBe(1);
    expect($items)->toBe([12]);
    $forwarder=new class extends App\Recorder {
        public function record(array &$items): int {return $this->add($items);}
    };
    expect($forwarder->record($items))->toBe(2);
    expect($items)->toBe([12,13]);
    $pairs=['a'=>[]];
    $pairs['a']['x']=$pairs['a']['y']=5;
    $pairs['a']['x']-=2;
    expect($pairs)->toBe(['a'=>['y'=>5,'x'=>3]]);
});
test('output positions',function(){
    $service=new Calculator;
    $out=[];
    $method=new ReflectionMethod(Calculator::class,'append');
    $count=$method->invokeArgs($service,[3,&$out]);
    expect($count)->toBe(1);
    expect($out)->toBe([3]);
    Closure::bind(function() use (&$out){
        $this->append(4,$out);
    },$service,Calculator::class)();
    expect($out)->toBe([3,4]);
    shuffle($out);
    expect(count($out))->toBe(2);
});
test('bound service',function(){
    $service=new Calculator;
    $n=5;
    $name='add';
    $args=[$n];
    expect(Closure::bind(fn()=>$this->add($n),$service,Calculator::class)())->toBe(6);
    expect(Closure::bind(fn()=>$this->{$name}(...$args),$service,Calculator::class)())->toBe(6);
    expect(Closure::bind(static fn(int $amount):int=>Calculator::plus($amount,$n),null,Calculator::class)(4))->toBe(9);
    expect($service->shouldContinue(1))->toBeTrue();
    expect(fn()=>$service->assertWithinPeriod(-1))->toThrow(LogicException::class);
});
test('context reference',function(){
    $this->items=[];
    $model=new class($this->items) {
        public function __construct(public array &$items){}
        public function take(): string {return array_shift($this->items);}
    };
    $this->items=['one','two'];
    expect($model->take())->toBe('one');
    expect($this->items)->toBe(['two']);
    Spy::$values=$this->items;
    expect(Spy::$values)->toBe(['two']);
});
PHP
php migration/unit.php "$dest/ExampleTest.php" "$dest/out" "$dest/Helpers.php" --sources="$dest/support" || { cat "$dest/out/report.json"; exit 1; }
rustc --test --edition=2021 -Dwarnings "$dest/out/tests.rs" -o "$dest/out/run"
UNIT_BOOTSTRAP="$dest/context.php" "$dest/out/run"
cat > "$dest/SharedTest.php" <<'PHP'
<?php
trait LocalValues {
    protected function offset(int $x): int {return $x+3;}
}
uses(LocalValues::class);
$items=[];
$record=function(int $item) use (&$items){ $items[]=$item; };
afterEach(function() use (&$items){
    expect($items)->toBe([7]);
    $items=[];
});
dataset('pairs',function(){
    $classes=['first'=>App\Calculator::class,'second'=>App\Recorder::class];
    foreach($classes as $label=>$class) {
        foreach(['a','b'] as $name) {
            yield "{$label} {$name}"=>[$class,$name];
        }
    }
});
test('shared cleanup',function(string $class,string $name) use($record){
    $record($this->offset(4));
    expect($class)->toBeString();
    expect($name)->toBeString();
})->with('pairs');
PHP
php migration/unit.php "$dest/SharedTest.php" "$dest/shared" || { cat "$dest/shared/report.json"; exit 1; }
rustc --test --edition=2021 -Dwarnings "$dest/shared/tests.rs" -o "$dest/shared/run"
UNIT_BOOTSTRAP="$dest/context.php" "$dest/shared/run" > "$dest/shared.log"
grep -q '4 passed' "$dest/shared.log"
mkdir "$dest/traits"
cat > "$dest/traits/Checks.php" <<'PHP'
<?php
namespace Tests\Traits;
trait Checks {
    private const array VALUES = ['valid'=>7];
    public function runExample($n) { return $this->checkLayer($n); }
    private function checkLayer($n) {
        expect(self::VALUES['valid'])->toBe(7);
        if ($n>0) {
            return $this->checkLayer($n-1);
        }
        return $n;
    }
}
PHP
cat > "$dest/trait-context.php" <<'PHP'
<?php
require __DIR__.'/traits/Checks.php';
function class_uses_recursive($object) {return class_uses($object);}
return new class { use Tests\Traits\Checks; };
PHP
cat > "$dest/RecursiveTest.php" <<'PHP'
<?php
test('recursive checks',function(int $n){ $this->runExample($n); })->with([1,2,3]);
PHP
php migration/unit.php "$dest/RecursiveTest.php" "$dest/recursive" --sources="$dest/traits" || { cat "$dest/recursive/report.json"; exit 1; }
test "$(grep -c '^fn _trait_fn_' "$dest/recursive/tests.rs")" = 1
rustc --test --edition=2021 -Dwarnings "$dest/recursive/tests.rs" -o "$dest/recursive/run"
UNIT_BOOTSTRAP="$dest/trait-context.php" "$dest/recursive/run"

mkdir -p "$dest/app/export"
echo 'sample' >"$dest/app/export/data"
cat > "$dest/stream-context.php" <<'PHP'
<?php
return new class {
    public function inspect(Closure $inspect): string {
        $path=__DIR__.'/app/export/data';
        $stream=fopen($path,'rb');
        try {
            $result=$inspect($stream);
            if (!is_resource($stream)) throw new Error('Stream closed by callback');
            try {
                \PestRustUnit\FixtureStreams::get(get_resource_id($stream));
            } catch (Error $e) {
                if ($e->getMessage()==='Unknown fixture stream') return basename($result);
                throw $e;
            }
            throw new Error('Stream still registered');
        } finally {
            fclose($stream);
        }
    }
};
PHP
cat > "$dest/StreamTest.php" <<'PHP'
<?php
test('borrow export only during callback', function () {
    $result=$this->inspect(function ($stream) {
        assert(is_resource($stream));
        return stream_get_meta_data($stream)['uri'];
    });
    expect($result)->toBe('data');
});
PHP
php migration/unit.php "$dest/StreamTest.php" "$dest/borrow"
rustc --test --edition=2021 -Dwarnings "$dest/borrow/tests.rs" -o "$dest/borrow/run"
UNIT_STORAGE="$(cd "$dest" && pwd -P)" UNIT_BOOTSTRAP="$dest/stream-context.php" "$dest/borrow/run"
