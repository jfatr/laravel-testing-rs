#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/helper.php" <<'PHP'
<?php
throw new RuntimeException('helpers must never execute');
const DEFAULT_SIZE = 3;
function triple(int $amount): int { return $amount * DEFAULT_SIZE; }
function applyValue(Closure $f, int $n): int { return $f($n); }
expect()->extend('toIncludeCode',function (string $code): object {
    $codes = array_column($this->value,'code');
    expect($codes)->toContain($code);
    return $this;
});
expect()->extend('toExcludeCode',function (string $code): object {
    expect(array_column($this->value,'code'))->not->toContain($code);
    return $this;
});
PHP
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
require getenv('UNIT_TEST_CONTEXT');
class Values {
    const MESSAGE = 'bad input';
    const WRONG = 'different';
    public function magic() { return 7; }
    public static function readContext() { return test()->magic(); }
    public static function invoke($fn) { return $fn(); }
    public static function bind($fn) { return $fn->call(new self()); }
    public static function reject() { throw new \DomainException('bad input'); }
    public static function recover($fn) {
        try { $fn(); } catch (\DomainException $e) { return $e->getMessage(); }
        return 'did not throw';
    }
    public static function codes() { return [['code'=>'x']]; }
    public static function identity($value) { return $value; }
    public function __toString() { return 'item'; }
    public function toArray() { return ['meta'=>['code'=>null]]; }
}
return new Values();
PHP
export UNIT_TEST_CONTEXT="$PWD/migration/unit/test-context.php"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/input.php" <<'PHP'
<?php
use App\Values;
test('preserves order and PHP key normalization on replacement',function () {
    $out = ['old'=>0];
    $copy = $out;
    foreach (['1','01',1,'old'] as $key) {
        $out[$key] = $key;
    }
    expect($out)->toBe(['old'=>'old',1=>1,'01'=>'01']);
    expect($copy)->toBe(['old'=>0]);
    expect(str_contains('abc',''))->toBeTrue();
    expect(str_contains('abc','bc'))->toBeTrue();
    expect(str_contains('abc','cd'))->toBeFalse();
    expect(str_contains('abc',2))->toBeFalse();
});
test('appends inside branches without changing a previous copy',function () {
    $out = [0];
    $copy = $out;
    $sparse = [4=>0];
    foreach ([1,2,3] as $entry) {
        $out[] = $entry;
        if ($entry === 2) {
            $out[] = 9;
        }
        $sparse[] = $entry;
    }
    expect($out)->toBe([0,1,2,9,3]);
    expect($copy)->toBe([0]);
    expect($sparse)->toBe([4=>0,5=>1,6=>2,7=>3]);
});
test('extensions retain original subject',function () {
    expect(Values::codes())->toIncludeCode('x')->not->toIncludeCode('y')->toExcludeCode('y')->toHaveCount(1);
    expect(Values::codes())->not->toExcludeCode('x');
});
test('keeps strict identity and keys',function () {
    $item = new Values();
    $values = new ArrayObject([$item,3,'four']);
    expect($values)->toContain($item,3)->not->toContain('3')->not->toContain(new Values());
    expect($item)->toHaveKey('meta.code')->toHaveKeys(['meta'])->not->toHaveKey('optional');
    expect('item:3')->toContain($item,3);
});
test('numeric strings and object conversions',function () {
    $price = Values::identity($raw = '12.5');
    expect($raw)->toBe('12.5');
    expect($price)->toBeGreaterThan('9')->toBeLessThan(13)->not->toBeLessThan('9');
    expect($price+2)->toBe(14.5);
    expect($price-2)->toBe(10.5);
    expect('a'.new Values())->toBe('aitem');
    expect(Values::identity('9007199254740993'))->toBeGreaterThan('9007199254740992');
});
test('stored callback exception',function () {
    $fail = fn() => Values::reject();
    expect($fail)->toThrow(DomainException::class, Values::MESSAGE);
});
test('negated exception',function () {
    expect(fn() => Values::identity(3))->not->toThrow(Throwable::class);
    expect(fn() => Values::reject())->not->toThrow(RuntimeException::class);
});
test('passes named function as a callback',function () {
    expect(Values::readContext())->toBe(7);
    expect(Values::bind(fn() => 5))->toBe(5);
    expect(Values::recover(fn() => Values::reject()))->toBe('bad input');
    expect(fn() => Values::invoke(fn() => Values::reject()))->toThrow(DomainException::class, 'bad input');
    expect(applyValue(triple(...),4))->toBe(12);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1" "$dest/helper.php"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite input
"$dest/input/run"
sed -e "s/2,9,3/2,8,3/" -e "s/1=>1/1=>2/" -e "s/Values::MESSAGE/Values::WRONG/" -e "s/not->toThrow(RuntimeException/not->toThrow(DomainException/" -e "s/->toIncludeCode('x')/->toIncludeCode('missing')/" -e "s/->not->toContain('3')/->toContain('3')/" -e "s/toBeGreaterThan('9')/toBeGreaterThan('20')/" -e "s/toBe(12)/toBe(11)/" "$dest/input.php" > "$dest/mutant.php"
compile_suite mutant
if "$dest/mutant/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 8 failed' "$dest/errors"
