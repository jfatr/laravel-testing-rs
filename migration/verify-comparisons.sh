#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply Composer autoload with PHPUnit}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
require getenv('AUTOLOAD_PATH');
enum Status: string { case Ready = 'ready'; case Closed = 'closed'; }
final class Price { public function __toString(): string { return '10.00'; } }
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Status;
const ALLOWED = [Status::Ready,Status::Closed];
test('enum data',function (Status $state,string $name) {
    expect($state)->toBeInstanceOf(BackedEnum::class);
    expect($state->value)->toBe($name);
    expect($state)->toBeIn([Status::Ready,Status::Closed]);
    expect(ALLOWED)->toEqualCanonicalizing([Status::Closed,Status::Ready]);
})->with(['first'=>[Status::Ready,Status::Ready->value],'second'=>[Status::Closed,'closed']]);
test('enum defaults resolve the imported case',function () {
    $read = fn(string $key = Status::Ready->value, string $label = Status::Closed->name) => [$key,$label];
    expect($read())->toBe(['ready','Closed']);
    expect($read('override'))->toBe(['override','Closed']);
});
test('loose comparison',function () {
    parse_str('a=b&n=2',$query);
    $this->assertSame('b',$query['a']);
    $this->assertStringContainsString('2',$query['n']);
    expect(compact('query'))->toMatchArray(['query'=>['a'=>'b','n'=>2]]);
    expect(['x'=>1])->toEqual(['x'=>'1'])->not->toEqual(['x'=>2]);
    expect([1,1,2])->not->toEqualCanonicalizing([2,2,1],'duplicate counts');
    expect('abc')->toMatch('/^a/', 'prefix');
    expect(new stdClass)->toBeInstanceOf(stdClass::class,'object type');
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite example
"$dest/example/run"
sed "s/\\[2,2,1\\]/[2,1,1]/" "$dest/example.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toEqualCanonicalizing at PHP line .*duplicate counts' "$dest/log"
grep -q '3 passed; 1 failed' "$dest/log"
# PHPUnit fails these five, and `not` does not turn the last one into a success.
cat > "$dest/texts.php" <<'PHP'
<?php
test('equal texts',function () { parse_str('a=10',$n); expect($n['a'])->toBeGreaterThanOrEqual('10')->toBeLessThanOrEqual('10.5'); });
test('at least',function () { parse_str('a=10.00',$n); expect($n['a'])->toBeGreaterThanOrEqual('10'); });
test('at most',function () { parse_str('a=10.00',$n); expect($n['a'])->toBeLessThanOrEqual('10'); });
test('at least, in a loop of PHP',function () {
    foreach (['10.00'] as $n) { $text=strtolower($n); expect($text)->toBeGreaterThanOrEqual('10'); }
});
test('an object at least 1',function () { expect(new \App\Price)->toBeGreaterThanOrEqual(1); });
test('empty prefix',function () { parse_str('a=10.00',$n); expect($n['a'])->not->toStartWith(''); });
PHP
compile_suite texts
if "$dest/texts/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 passed; 5 failed' "$dest/log"
grep -q 'native_check(' "$dest/texts/bindings.php" "$dest/texts/strict.php"
grep -q 'toBeGreaterThanOrEqual at PHP line 6' "$dest/log"
cat > "$dest/delta.php" <<'PHP'
<?php
test('inside tolerance',function () {
    expect(1.05)->toEqualWithDelta(1.0,0.1)->not->toEqualWithDelta(1.0,0.01);
});
test('outside tolerance',function () {
    expect(1.2)->toEqualWithDelta(1.0,0.1,'tolerance');
});
test('explicit failure cannot be swallowed',function () {
    expect(true)->toBeTrue();
    $this->fail('explicit failure');
});
PHP
compile_suite delta
if "$dest/delta/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toEqualWithDelta at PHP line' "$dest/log"
grep -q 'explicit failure' "$dest/log"
grep -q '1 passed; 2 failed' "$dest/log"
cat > "$dest/nativeeq.php" <<'PHP'
<?php
test('equality checks in a PHP loop use the PHPUnit constraints',function () {
    $class=App\Status::class;
    foreach (['ready','closed'] as $value) {
        $length=strlen($value);
        $rounded=round($length/2,1);
        expect($class::from($value)->value)->toBe($value)
            ->and([$length,abs(-1)])->toEqualCanonicalizing([1,$length])
            ->and((float)$length)->toEqual($length)->toEqualWithDelta($rounded*2+0.001,0.01);
    }
});
test('a failing equality check in a PHP loop keeps its message',function () {
    foreach ([1,2] as $n) {
        $length=strlen((string)$n);
        $half=round($n/2,1);
        expect(abs($half))->toEqualWithDelta(5,0.1,'too far');
    }
});
PHP
compile_suite nativeeq
grep -q 'native_check(' "$dest/nativeeq/bindings.php" "$dest/nativeeq/strict.php"
if "$dest/nativeeq/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q 'toEqualWithDelta at PHP line 16 - too far' "$dest/log"
grep -q '1 passed; 1 failed' "$dest/log"
cat > "$dest/keys.php" <<'PHP'
<?php
test('nested and literal keys',function () {
    $data = ['a'=>['b'=>1,'n'=>null],'a.b'=>'2'];
    expect($data)->toHaveKey('a.b',2)->toHaveKey('a.n',null)
        ->not->toHaveKey('a.missing',null)->not->toHaveKey('a.b',1);
    expect((object)['items'=>[42]])->toHaveKey('items.0',42);
});
test('absent',function () {
    expect([])->toHaveKey('missing',null,'missing key');
});
test('unequal',function () {
    expect(['a'=>1])->toHaveKey('a',2,'wrong value');
});
PHP
compile_suite keys
if "$dest/keys/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 passed; 2 failed' "$dest/log"
grep -q 'missing key' "$dest/log"
grep -q 'wrong value' "$dest/log"
