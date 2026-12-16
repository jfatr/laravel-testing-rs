#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
namespace App;
require getenv('FIXTURE_AUTOLOAD');
final class Sample {
    private string $name = 'nested';
    public int $reads = 0;
    public function toArray(): array { ++$this->reads; return ['name'=>$this->name,'count'=>3]; }
    public function wrap(string $value): string { return '['.$value.']'; }
    public static function items(): \ArrayObject { return new \ArrayObject; }
    public static function name(): string { return 'sample'; }
    public static function handler(): array { return [self::class,'name']; }
}
return new \stdClass();
PHP
export FIXTURE_AUTOLOAD="${1:?Supply Composer autoload with PHPUnit and Mockery}"
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use App\Sample;
function makeRow(string $name): Closure { return fn(): array => ['name'=>$name]; }
test('resolve a factory after setup',function(array $row,string $expected) {
    expect($row)->toBe(['name'=>$expected]);
})->with(['sample'=>[makeRow('expected'),'expected']]);
test('bind to the object rather than the test',function() {
    $sample = new Sample;
    $name = (fn (): string => $this->name)->call($sample);
    expect($name)->toBe('nested');
    $test = $sample;
    $label = (fn (): string => $this->wrap($this->wrap($name)))->call($test);
    expect($label)->toBe('[[nested]]');
    $bound = (fn (string $input) => $this->wrap($input))->call($sample, 'value');
    expect($bound)->toBe('[value]');
    $callback = Sample::handler();
    expect($callback())->toBe('sample');
});
test('mutate an object by offset and match decimal strings',function() {
    $items = Sample::items();
    $items[] = '72.00';
    expect(['rate'=>$items[0]])->toMatchArray(['rate'=>72]);
});
test('branch counts explicit assertions',function() {
    $skip = false;
    if ($skip) { expect(1)->toBe(2); } else { $this->addToAssertionCount(1); }
});
test('select only one assignment',function(string $key) {
    $left = 3;
    $right = 4;
    match ($key) {
        'left' => $left = 5,
        'right' => $right = 6,
        default => throw new InvalidArgumentException('unexpected'),
    };
    expect([$left,$right])->toBe($key === 'left' ? [5,4] : [3,6]);
})->with(['left','right']);
test('keep successful locals',function() {
    foreach (range(1,3) as $n) { $last = $n * 2; }
    try { $value = $last + 1; } finally { expect($last)->toBe(6); }
    expect($value)->toBe(7);
})->repeat(2);
test('run when enabled',function() {
    expect(['a','b'])->toHaveCount(2)->each(fn($item)=>$item->toBeString()->not->toBeEmpty());
})->skip(fn()=>!function_exists('strlen'),'requires strings');
test('conditional skip',function() {
    expect(1)->toBe(0);
})->skip(fn()=>function_exists('strlen'),'known reason');
test('suffix exception',function() {
    expect(2)->toBe(2);
    $this->expectException(InvalidArgumentException::class);
    throw new InvalidArgumentException('expected');
});
test('verify a mock without expect',function() {
    $mock = Mockery::mock();
    $mock->shouldReceive('touch')->once();
    $mock->touch();
});
test('typed data',function(float $n,string $class){
    expect($n)->toBe(-5.0);
    expect(fn()=>throw new InvalidArgumentException('input'))->toThrow($class,'input');
})->with(['value'=>[-5,InvalidArgumentException::class]]);
test('dynamic subset and numeric path',function() {
    expect([1,1])->each(fn($item)=>$item->toBe(1));
    expect(['n'=>3])->not->toMatchArray(['n'=>3,'other'=>1]);
    expect(['n'=>3])->not->toMatchArray(['n'=>4]);
    $collection = Sample::items();
    $collection[] = 'first';
    $collection[] = 'second';
    [$first,$second] = $collection;
    expect($first)->toBe('first');
    expect($second)->toBe('second');
    $row = ['alternatives'=>[], 'main'=>[['id'=>'chosen']]];
    $id = $row['alternatives'][0]['id'] ?? $row['main'][0]['id'] ?? null;
    expect($id)->toBe('chosen');
    expect($row['missing'][0]['id'] ?? null)->toBeNull();
    expect($collection[0][1] ?? null)->toBe('i');
    $sample = new Sample();
    expect($sample)->toMatchArray(['name'=>'nested','count'=>3])->toBeObject();
    expect($sample->reads)->toBe(1);
    $fields=['count'=>3];
    expect($sample)->toMatchArray($fields);
    expect($sample->reads)->toBe(2);
    $subset = ['n'=>3];
    expect(['n'=>3,'x'=>4])->toMatchArray($subset);
    expect(['n'=>3,'x'=>4])->toMatchArray(array_merge([],$subset));
    expect(['ok'])->{0}->toBe('ok');
});
test('typed exception inspector runs its checks',function() {
    expect(fn()=>throw new InvalidArgumentException('reason'))->toThrow(
        fn (InvalidArgumentException $e): \Pest\Expectation => expect($e->getMessage())->toBe('reason')
    );
});
test('computed keys and an assigned subset',function() {
    $keys=['a','b'];
    $this->part=['b'=>2];
    expect(['a'=>1,'b'=>2])->toHaveKeys($keys)->toMatchArray($this->part);
});
test('retain a variable from a proven nonempty loop',function() {
    $pairs=[[1,4],[2,5]];
    foreach ($pairs as [$left,$right]) {
        $sum=$left+$right;
    }
    expect($sum)->toBe(7);
});
PHP
build() {
    php migration/unit-batch.php "$dest/$1" "$dest/$1.php"
    php -l "$dest/$1/bindings.php"
    rustc --edition 2021 -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
cp "$dest/ExampleTest.php" "$dest/good.php"
build good
"$dest/good/run" 2>&1 | tee "$dest/result"
grep -q '16 passed; 0 failed' "$dest/result"
grep -q "1 ignored" "$dest/result"
grep -q "skipped: known reason" "$dest/result"
sed -e "s/toBe('reason')/toBe('wrong')/" -e 's/\$mock->touch();/\$unused = 1;/' -e 's/throw new InvalidArgumentException(\x27expected\x27);/\$unused = 2;/' "$dest/good.php" > "$dest/bad.php"
build bad
if "$dest/bad/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '3 failed' "$dest/errors"
grep -q "1 ignored" "$dest/errors"
