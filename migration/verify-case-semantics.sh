#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/boot.php"
# Observe the count around each call. A helper with a skipped branch
# must not pass just because a previous call made an assertion.
mkdir "$dest/tests"
cat > "$dest/tests/Helpers.php" <<'PHP'
<?php
function checkValue(int $n): void {
    if ($n) \PHPUnit\Framework\Assert::assertSame(1,$n);
}
PHP
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
require getenv('FIXTURE_AUTOLOAD');
require __DIR__.'/tests/Helpers.php';
return new \stdClass();
PHP
cat > "$dest/check.php" <<'PHP'
<?php
test('runs a check',function() { checkValue(1); });
test('fails a check',function() { checkValue(2); });
test('no check',function() { checkValue(0); });
PHP
export FIXTURE_AUTOLOAD="${1:?Supply Composer autoload with PHPUnit and Mockery}"
php migration/unit-batch.php "$dest/check" --sources="$dest/tests/Helpers.php" "$dest/check.php"
rustc --edition 2021 -D warnings "$dest/check/tests.rs" -o "$dest/check/run"
if "$dest/check/run" > "$dest/check.log" 2>&1; then exit 1; fi
grep -q '1 passed; 2 failed' "$dest/check.log"
cat > "$UNIT_BOOTSTRAP" <<'PHP'
<?php
namespace App;
require getenv('FIXTURE_AUTOLOAD');
final class Sample {
    private string $name = 'nested';
    public int $reads = 0;
    public static function leaf(array $node): string {
        for ($i=0; $i<65; ++$i) $node=$node['content'][0];
        return $node['text'];
    }
    public function toArray(): array { ++$this->reads; return ['name'=>$this->name,'count'=>3]; }
    public function wrap(string $value): string { return '['.$value.']'; }
    public static function reject(): void {
        \PHPUnit\Framework\Assert::assertSame('accepted','rejected','the service declined');
    }
    public static function refuse(): self { throw new \DomainException('refused'); }
    public static function items(): \ArrayObject { return new \ArrayObject; }
    public static function name(): string { return 'sample'; }
    public static function handler(): array { return [self::class,'name']; }
}
return new \stdClass();
PHP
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
test('expects a PHPUnit assertion from the application',function () {
    Sample::reject();
})->throws(\PHPUnit\Framework\AssertionFailedError::class,'the service declined');
test('checks an application assertion in toThrow',function () {
    expect(fn()=>Sample::reject())->toThrow(\PHPUnit\Framework\AssertionFailedError::class,'the service declined');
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
test('run for a false closure',function() {
    expect(1)->toBe(1);
})->skip(function () { return !function_exists('strlen'); }, 'must run');
test('skip for a true closure',function() {
    expect(1)->toBe(0);
})->skip(function () { return function_exists('strlen'); }, 'closure reason');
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
    $document = json_decode('{"data":null,"list":{"a":{"name":"one"}}}');
    $rows = (array) $document->list;
    expect($rows['a']->name ?? null)->toBe('one')->and($rows['b']->name ?? null)->toBeNull();
    expect($rows['b']?->name ?? 'none')->toBe('none')->and($document->data?->name ?? 'none')->toBe('none');
    expect($document->data->name ?? 'none')->toBe('none')->and($document->missing->name ?? 'none')->toBe('none');
    expect($document->missing['c'] ?? 1)->toBe(1);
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
test('deep document reaches the application validator',function() {
    $node = ['text'=>'leaf'];
    for ($i=0; $i<65; ++$i) $node = ['content'=>[$node]];
    expect(\App\Sample::leaf($node))->toBe('leaf');
});
test('overlay and restore selected server keys',function() {
    $_SERVER['UNIT_OLD'] = 'old';
    $env = ['UNIT_OLD'=>'new','UNIT_EXTRA'=>'extra'];
    $previous = array_intersect_key($_SERVER, $env);
    $_SERVER = [...$_SERVER, ...$env];
    try {
        expect($_SERVER['UNIT_OLD'])->toBe('new')->and($_SERVER['UNIT_EXTRA'])->toBe('extra');
        $_SERVER['UNIT_OTHER'] = 'keep';
    } finally {
        $_SERVER = [...array_diff_key($_SERVER, $env), ...$previous];
    }
    expect($_SERVER['UNIT_OLD'])->toBe('old')->and(array_key_exists('UNIT_EXTRA',$_SERVER))->toBeFalse()
        ->and($_SERVER['UNIT_OTHER'])->toBe('keep');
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
grep -q '21 passed; 0 failed' "$dest/result"
grep -q "2 ignored" "$dest/result"
grep -q "skipped: closure reason" "$dest/result"
grep -q "skipped: known reason" "$dest/result"
sed -e "s/toBe('reason')/toBe('wrong')/" -e 's/\$mock->touch();/\$unused = 1;/' -e 's/throw new InvalidArgumentException(\x27expected\x27);/\$unused = 2;/' "$dest/good.php" > "$dest/bad.php"
sed -i.bak -e "/toThrow/s/[^ (]*AssertionFailedError::class,'the service declined'/DomainException::class,'the service declined'/" \
    -e "s/AssertionFailedError::class,'the service declined'/AssertionFailedError::class,'wrong detail'/" "$dest/bad.php"
build bad
if "$dest/bad/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '5 failed' "$dest/errors"
grep -q "2 ignored" "$dest/errors"
grep -q 'wrong exception type' "$dest/errors"
grep -q 'wrong exception message' "$dest/errors"
# The type of an arrow function is part of what toThrow() sees.
cat > "$dest/typed.php" <<'PHP'
<?php
use App\Sample;
test('expects the TypeError',function () { expect(fn (): int => strtoupper('x'))->toThrow(TypeError::class); });
test('converts a weak type',function () { expect(fn (): int => strtoupper('5'))->not->toThrow(TypeError::class); });
test('expects an exception of its callback',function () { expect(fn (): Sample => Sample::refuse())->toThrow(DomainException::class,'refused'); });
test('expects that a function does not return',function () { expect(fn (): never => strtoupper('x'))->toThrow(TypeError::class); });
test('fails for the TypeError',function () { expect(fn (): int => strtoupper('x'))->not->toThrow(TypeError::class); });
PHP
build typed
if "$dest/typed/run" > "$dest/typed.log" 2>&1; then exit 1; fi
grep -q '4 passed; 1 failed' "$dest/typed.log" || { cat "$dest/typed.log"; exit 1; }
cat > "$dest/message.php" <<'PHP'
<?php
test('reads the message of a TypeError',function () { expect(fn (): int => strtoupper('x'))->toThrow(TypeError::class,'must be of type int'); });
PHP
php migration/unit.php "$dest/message.php" "$dest/message" > "$dest/message.log" 2>&1 || true
grep -q 'message of a typed callback in toThrow()' "$dest/message/report.json" || { cat "$dest/message.log" "$dest/message/report.json"; exit 1; }
# What Rust asserts is no exception that a test can expect or catch: PHP has these cases whole.
cat > "$dest/php.php" <<'PHP'
<?php
use App\Sample;
use PHPUnit\Framework\AssertionFailedError;
use PHPUnit\Framework\ExpectationFailedException;
test('names the concrete class',function () { Sample::reject(); })->throws(ExpectationFailedException::class);
test('expects the failure of expect()',function () { expect(1)->toBe(2); })->throws(AssertionFailedError::class);
test('expects it in toThrow',function () { expect(function () { expect(1)->toBe(2); })->toThrow(AssertionFailedError::class); });
test('expects any exception in toThrow',function () { expect(function () { expect(1)->toBe(2); })->toThrow(Throwable::class); });
test('nests toThrow',function () {
    expect(function () { expect(fn()=>Sample::reject())->toThrow(DomainException::class); })->toThrow(AssertionFailedError::class);
});
PHP
php migration/unit.php "$dest/php.php" "$dest/php" > "$dest/php.log" 2>&1 || true
[[ $(grep -c 'an assertion made in Rust' "$dest/php/report.json") -eq 4 ]] || { cat "$dest/php.log" "$dest/php/report.json"; exit 1; }
[[ $(grep -c 'only application classes may be called: ' "$dest/php/report.json") -eq 1 ]] || { cat "$dest/php/report.json"; exit 1; }
