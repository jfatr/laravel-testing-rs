#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cat > "$dest/service.php" <<'PHP'
<?php
namespace App;
final class Processor {
    public array $seen = [];
    public static function collection(): \ArrayObject {
        trigger_error('diagnostic outside the protocol', E_USER_NOTICE);
        return new \ArrayObject(['left'=>['id'=>42]]);
    }
    public function next(int $value): ?self { return $value ? $this : null; }
    public function values(): array { return ['id'=>7]; }
    public function remember(string $key, int $n): void { $this->seen[$key] = $n; }
    public static function apply(array $values, callable $fn): array { return array_map($fn,$values); }
    public static int $calls = 0;
    public static function once(): int { return ++self::$calls; }
    public static function twice(int $n): int { return 2*$n; }
    public static function fail(): int { throw new \LogicException('unexpected branch'); }
}
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Processor;
const INITIAL = ['nested'=>[true,null,-1], '02'=>'keep'];
describe('optional calls', function () {
    function choose(Processor|string $choice): Processor|string { return $choice; }
    test('skips the rest of the chain on null', function () {
        $p = new Processor();
        $absent = null;
        expect($absent?->next(Processor::fail())->values()[Processor::fail()])->toBeNull();
        expect($p->next(0)?->next(Processor::fail())?->seen)->toBeNull();
        expect(choose($p)?->next(1)->values()['id'])->toBe(7);
        expect(choose('ok'))->toBe('ok');
        expect($p instanceof Processor)->toBeTrue();
        expect(parse_url('https://example.org/a', PHP_URL_PATH))->toBe('/a');
    });
});
test('literal dotted keys, nested offsets and mixed numeric comparisons', function () {
    $data = ['errors.0.name'=>null,'items'=>[['value'=>1]]];
    expect($data)->toHaveKeys(['errors.0.name','items.0.value'])->not->toHaveKey('items.00.value');
    expect(5.0)->toBeLessThanOrEqual(10)->toBeGreaterThan(4)->toBeGreaterThanOrEqual(5);
    expect(2)->toBeLessThan(2.5);
});
test('keyed filters and nested list targets',function () {
    $out = new Processor();
    $values = array_filter(['a'=>1,'b'=>2,'c'=>3],fn(int $v,string $k)=>$v > 1 && $k !== 'c',ARRAY_FILTER_USE_BOTH);
    expect($values)->toBe(['b'=>2]);
    foreach ([['a',[2,3]],['b',[4,5]]] as [$name,[$n,$factor]]) {
        $out->remember($name,$n * $factor);
    }
    expect($out->seen)->toBe(['a'=>6,'b'=>20]);
});
test('nested writes and offsets', function () {
    $values = ['before'=>['remove'=>'x']];
    $values['before']['keep'][] = 'a';
    unset($values['before']['remove']);
    $amount = null;
    $amount ??= 4;
    $amount ??= Processor::fail();
    $amount += 2;
    $amount -= 1;
    $label = 'a';
    $label .= 'b';
    expect($values)->toBe(['before'=>['keep'=>['a']]]);
    expect($amount)->toBe(5)->and($label)->toBe('ab');
    expect(Processor::collection()['left']['id'])->toBe(42);
});
test('array keys and copies', function () {
    $values = INITIAL;
    $original = $values;
    $key = '2';
    $values[$key] = 'first';
    $values[] = 'next';
    $values['02'] = 'updated';
    expect($original['02'])->toBe('keep');
    expect($values[$key])->toBe('first');
    expect($values)->toBe(['nested'=>[true,null,-1],'02'=>'updated',2=>'first',3=>'next']);
    expect([$key=>'a',2=>'b','c'])->toBe([2=>'b',3=>'c']);
    $build = fn(array $options = ['x'=>-2]) => $options['x'];
    expect($build())->toBe(-2);
    expect(parse_url('https://example.org/path')['path'])->toBe('/path');
});
test('nested callbacks capture by value', function () {
    $base = 2;
    $fn = function (int $value) use ($base): array {
        return Processor::apply([$value, $base], fn(int $n): int => Processor::twice($n));
    };
    $base = 3;
    expect(Processor::apply([1,4],$fn))->toBe([[2,4],[8,4]]);
});
test('named callback arguments and spread', function () {
    $make = fn(string $name = 'guest', array $attributes = []) => ['name'=>$name,...$attributes];
    expect($make(attributes: ['id'=>7]))->toBe(['name'=>'guest','id'=>7]);
});
test('destructuring and keyed iteration', function () {
    $out = new Processor();
    [$a,,$b] = [2,3,4];
    ['n'=>$c] = ['n'=>7];
    foreach (['x'=>$a,'y'=>$b,'z'=>$c] as $key=>$value) {
        $double = Processor::twice($value);
        $out->remember($key,$double);
    }
    expect($out->seen)->toBe(['x'=>4,'y'=>8,'z'=>14]);
});
test('branches are lazy', function () {
    $key = 'two';
    $n = match ($key) {
        'zero' => Processor::fail(),
        'one','two' => Processor::twice(1),
        default => throw new LogicException('no match'),
    };
    if ($n !== 2 || (false && Processor::fail())) { Processor::fail(); }
    expect($n === 2 ? $n : Processor::fail())->toBe(2);
});
test('shorthand ternary evaluates the input once',function () {
    expect(Processor::once() ?: Processor::fail())->toBe(1);
    expect(Processor::once())->toBe(2);
    expect('0' ?: 'fallback')->toBe('fallback');
    $number = '12';
    expect(-$number)->toBe(-12);
});
test('binary values survive PHP round trips',function () {
    $data = random_bytes(24);
    expect(strlen($data))->toBe(24);
    expect(base64_decode(base64_encode($data),true))->toBe($data);
    expect(hash('sha256','abc'))->toBe('ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad');
    expect(hash_equals(hash_hmac('sha256','example',$data),hash_hmac('sha256','example',$data)))->toBeTrue();
});
PHP
php migration/unit.php "$dest/example.php" "$dest/out"
export UNIT_BOOTSTRAP="$dest/service.php"
rustc --edition 2021 --test -D warnings "$dest/out/tests.rs" -o "$dest/out/run"
"$dest/out/run"
cat > "$dest/conditional.php" <<'PHP'
<?php
test('conditional unset needs review', function () {
    $data = ['key'=>1];
    if (true) { unset($data['key']); }
    expect($data['key'])->toBe(1);
});
test('loop carried state needs review', function () {
    $sum = 0;
    foreach ([1,2] as $value) { $sum = $sum + $value; }
    expect($sum)->toBe(0);
});
test('conditional list assignment needs review', function () {
    $initial = 1;
    if (true) { [$initial] = [2]; }
    expect($initial)->toBe(1);
});
test('mutation in a branch needs review', function () {
    $values = ['before'];
    if (true) { $values[0] = 'after'; }
    expect($values)->toBe(['before']);
});
PHP
status=0
php migration/unit.php "$dest/conditional.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
