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
expect()->extend('toEqualSwitch',function(bool $enabled): object {
    $this->toBe($enabled);
    return $this;
});
expect()->extend('toBeAvailable',function(): void {
    $this->not->toBeNull();
    $this->toBeString()->not->toBeEmpty();
});
expect()->extend('toHaveLabel',fn(string $label) => expect($this->value['label'])->toBe($label));
expect()->extend('toDescribeEntry',function(string $label): void {
    expect($this->value)->toHaveKey('label');
    expect($this->value['label'])->toEqual($label);
});
expect()->extend('toHaveRank',function(int $rank) {
    return expect($this->value['rank'])->toBe($rank);
});
expect()->extend('toPassInspection',function (): object {
    $input = $this->value;
    expect($input)->toBeString('inspection requires text');
    $result = \App\Values::inspect($input);
    expect($result['ok'])->toBeTrue('inspection: '.implode(', ', $result['issues'] ?: ['none']));
    return $this;
});
expect()->extend('toIdentify',function (string $kind): object {
    $row = $this->value;
    expect($row)->toHaveKey('kind')->toHaveKey('code')->toHaveKey('details');
    expect($row['kind'])->toBe($kind);
    return $this;
});
expect()->extend('toExpose',function (array $columns): object {
    $values = $this->value;
    foreach ($columns as $column) {
        expect($values)->toHaveKey($column);
    }
    return $this;
});
expect()->extend('toListEntries',function (int $size): object {
    expect($this->value)->toBeArray()->toHaveCount($size,"Expected $size rows, got ".count($this->value));
    return $this;
});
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
if (getenv('EXTENSION_PHPUNIT')) require getenv('EXTENSION_PHPUNIT');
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
    public static function inspect(string $input): array {
        if ($input==='error') throw new \DomainException('inspection unavailable');
        return ['ok'=>$input==='clean','issues'=>$input==='clean' ? [] : ['first','second']];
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
    expect(fn() => Values::reject())->not->toThrow(DomainException::class,'other diagnostic');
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
    php migration/unit.php "$dest/$1.php" "$dest/$1" "$dest/helper.php" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite input
"$dest/input/run"
sed -e "s/2,9,3/2,8,3/" -e "s/1=>1/1=>2/" -e "s/Values::MESSAGE/Values::WRONG/" -e "s/other diagnostic/bad/" -e "s/->toIncludeCode('x')/->toIncludeCode('missing')/" -e "s/->not->toContain('3')/->toContain('3')/" -e "s/toBeGreaterThan('9')/toBeGreaterThan('20')/" -e "s/toBe(12)/toBe(11)/" "$dest/input.php" > "$dest/mutant.php"
compile_suite mutant
if "$dest/mutant/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 8 failed' "$dest/errors"
cat > "$dest/compound.php" <<'PHP'
<?php
test('chained checks retain subject',function(){
    expect(['code'=>1,'kind'=>'book','details'=>[]])->toIdentify('book')->toBeArray();
});
test('loop over columns',function(){
    expect(['a'=>null,'b'=>2])->toExpose(['a','b']);
});
test('chain with message',function(){
    expect([1,2])->toListEntries(2);
});
PHP
compile_suite compound
UNIT_REPORT_CHECKS=1 "$dest/compound/run" --test-threads=1 --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
grep -q 'case_0: 5 checks' "$dest/checks"
test "$(grep -c ': 2 checks' "$dest/checks")" = 2
sed -e "s/'code'=>1/'other'=>1/" -e "s/'b'=>2/'z'=>2/" -e 's/toListEntries(2)/toListEntries(3)/' "$dest/compound.php" > "$dest/invalid.php"
compile_suite invalid
if "$dest/invalid/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 3 failed' "$dest/errors"
grep -q 'Expected 3 rows, got 2' "$dest/errors"
cat > "$dest/opposite.php" <<'PHP'
<?php
test('missing column stops the loop',function(){
    expect(['a'=>1])->not->toExpose(['a','b','c'])->toBeArray();
});
test('custom checks in callbacks',function(){
    expect([['a'=>1],['a'=>2]])->sequence(fn($v) => $v->toExpose(['a']));
    expect(['a'=>1])->when(true,fn($v) => $v->toExpose(['a']));
});
PHP
compile_suite opposite
UNIT_REPORT_CHECKS=1 "$dest/opposite/run" --test-threads=1 --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
test "$(grep -c ': 3 checks' "$dest/checks")" = 2
cat > "$dest/allfound.php" <<'PHP'
<?php
test('all keys present',function(){ expect(['a'=>1])->not->toExpose(['a']); });
test('empty loop has no failed predicate',function(){ expect([])->not->toExpose([]); });
PHP
compile_suite allfound
if "$dest/allfound/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors"

cat > "$dest/inspection.php" <<'PHP'
<?php
test('computed result preserves subject',function(){
    expect('clean')->toPassInspection()->toBe('clean');
});
PHP
compile_suite inspection
UNIT_REPORT_CHECKS=1 "$dest/inspection/run" --nocapture 2>"$dest/checks"
grep -q 'case_0: 3 checks' "$dest/checks"
cat > "$dest/rejected.php" <<'PHP'
<?php
test('rejects before inspection',function(){ expect([])->toPassInspection(); });
test('reports all issues',function(){ expect('bad')->toPassInspection(); });
PHP
compile_suite rejected
if "$dest/rejected/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors"
grep -q 'inspection requires text' "$dest/errors"
grep -q 'inspection: first, second' "$dest/errors"
cat > "$dest/negated.php" <<'PHP'
<?php
test('stops before typed service call',function(){ expect([])->not->toPassInspection()->toBeArray(); });
test('fails only the final condition',function(){ expect('bad')->not->toPassInspection()->toBe('bad'); });
test('short circuit missing key',function(){ expect([])->not->toIdentify('book'); });
test('opposite chained predicates',function(){ expect([1])->not->toListEntries(2); });
PHP
compile_suite negated
UNIT_REPORT_CHECKS=1 "$dest/negated/run" --test-threads=1 --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
grep -q 'case_0: 2 checks' "$dest/checks"
grep -q 'case_1: 3 checks' "$dest/checks"
grep -q 'case_2: 1 checks' "$dest/checks"
cat > "$dest/notwrong.php" <<'PHP'
<?php
test('all predicates hold',function(){ expect('clean')->not->toPassInspection(); });
test('propagate service error',function(){ expect('error')->not->toPassInspection(); });
PHP
compile_suite notwrong
if "$dest/notwrong/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/errors" || { cat "$dest/errors"; exit 1; }
grep -q 'unexpected match for toPassInspection' "$dest/errors"
grep -Eq 'ServiceException|unexpected exception from PHP service' "$dest/errors" || { cat "$dest/errors"; exit 1; }
cat > "$dest/variants.php" <<'PHP'
<?php
test('direct macro methods',function(){
    expect(false)->toEqualSwitch(false)->not->toEqualSwitch(true);
    expect('ready')->toBeAvailable();
    expect(null)->not->toBeAvailable();
});
test('arrow, void and returned expectations retain subject',function(){
    expect(['label'=>'a','rank'=>3])->toHaveLabel('a')->toDescribeEntry('a')->toHaveRank(3)->toBeArray();
});
test('opposite equality stops after mismatch',function(){
    expect(['label'=>'a'])->not->toDescribeEntry('b');
    expect([])->not->toDescribeEntry('b');
});
PHP
export EXTENSION_PHPUNIT="$PWD/baseline/vendor/autoload.php"
compile_suite variants
"$dest/variants/run"
cat > "$dest/invalidvariants.php" <<'PHP'
<?php
test('direct mismatch',function(){ expect(true)->toEqualSwitch(false); });
test('direct opposite mismatch',function(){ expect('ready')->not->toBeAvailable(); });
test('wrong arrow value',function(){ expect(['label'=>'a'])->toHaveLabel('b'); });
test('wrong returned value',function(){ expect(['rank'=>3])->toHaveRank(4); });
test('opposite accepts no matches',function(){ expect(['label'=>'a'])->not->toDescribeEntry('a'); });
PHP
compile_suite invalidvariants
if "$dest/invalidvariants/run" > "$dest/errors" 2>&1; then exit 1; fi
grep -q '0 passed; 5 failed' "$dest/errors" || { cat "$dest/errors"; exit 1; }
