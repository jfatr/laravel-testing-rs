#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace App;
final class Source {
    public static function emit(callable $fn): void { $fn(1); $fn(2); }
    public static function pair($a,$b): array { return [$a,$b]; }
}
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Source;
function record(int $n): array {
    $items = [];
    Source::emit(function (int $value) use (&$n,&$items) {
        $n++;
        if ($value > 1) { $items[] = $n; }
    });
    return [$n,$items];
}
describe('closed reference helper',function(){
    $add = function(int $n,array &$out): void {
        $out[] = $n;
        if ($n<0) throw new RuntimeException('negative');
    };
    test('direct call shares, arrow copies',function() use ($add) {
        $items = [];
        $add(2,$items);
        expect(fn()=>$add(-1,$items))->toThrow(RuntimeException::class,'negative');
        expect($items)->toBe([2]);
    });
});
test('captures survive calls and keep snapshots separate',function () {
    if ($bound = Source::pair(1,2)) { expect($bound)->toBe([1,2]); }
    expect($bound)->toHaveCount(2);
    $flag = false;
    try { if ($bound) { $flag = true; } } catch (Throwable) {}
    expect($flag)->toBeTrue();
    $remaining = 2;
    expect(false && --$remaining===1)->toBeFalse();
    expect(true && --$remaining===1)->toBeTrue();
    expect($remaining)->toBe(1);
    expect(preg_split('/,/',',ok',-1,PREG_SPLIT_NO_EMPTY))->toBe(['ok']);
    expect(@file_get_contents('/missing-read-fixture'))->toBeFalse();
    $seen = [];
    $visit = function(int $n) use (&$visit,&$seen): void {
        $seen[] = $n;
        if ($n > 0) { $visit($n-1); }
    };
    $visit(3);
    expect($seen)->toBe([3,2,1,0]);
    $rows = [['name'=>'sample','id'=>1]];
    $clean = tap($rows,function(&$items){ unset($items[0]['name']); });
    expect($clean)->toBe([['id'=>1]]);
    expect($rows[0]['name'])->toBe('sample');
    expect(true xor false)->toBeTrue();
    expect(1 xor 'yes')->toBeFalse();
    $n = 3;
    $read = fn() => $n;
    $next = function () use (&$n) { ++$n; return $n; };
    $reset = function () use (&$n) { $n = 1; };
    expect(Source::pair($n,$next()))->toBe([3,4]);
    $n = 9;
    expect($next())->toBe(10);
    $reset();
    expect($n)->toBe(1);
    expect($read())->toBe(3);
    expect(record(4))->toBe([6,[6]]);
    expect($n)->toBe(1);
});
test('nested callbacks use the same array',function () {
    $log = [];
    Source::emit(function ($outer) use (&$log) {
        Source::emit(function ($inner) use (&$log,$outer) {
            $log[] = [$outer,$inner];
        });
    });
    expect($log)->toBe([[1,1],[1,2],[2,1],[2,2]]);
});
test('conditional capture and loop writes',function () {
    $count = 0;
    $values = [1,2,3];
    if (true) {
        Source::emit(function ($value) use (&$count) { $count += $value; });
    }
    foreach ($values as $n) { $count += $n; }
    expect($count)->toBe(9);
    $append = function () use (&$values) { $values[] = 4; return 5; };
    $values[] = $append();
    expect($values)->toBe([1,2,3,4,5]);
    expect(function () use (&$count) {
        $count++;
        throw new RuntimeException('example');
    })->toThrow(RuntimeException::class);
    expect($count)->toBe(10);
    $change = function () use (&$count) { $count = 4; return 5; };
    $count += $change();
    expect($count)->toBe(9);
    $items = function () use (&$count) { $count = 2; return [1,2]; };
    expect(array_map(fn($n) => $n + $count,$items()))->toBe([10,11]);
    expect($count)->toBe(2);
});
PHP
compile_suite() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
compile_suite example
"$dest/example/run"
sed 's/++$n;/--$n;/;s/$log\[\] =/$log[0] =/;s/toBe(9)/toBe(0)/' "$dest/example.php" > "$dest/bad.php"
compile_suite bad
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 passed; 3 failed' "$dest/log"
cat > "$dest/review.php" <<'PHP'
<?php
test('unknown capture',function () {
    $read = function () use (&$missing) { return $missing; };
    expect($read())->toBeNull();
});
test('unset breaks the alias',function () {
    $n = 1;
    $read = function () use (&$n) { return $n; };
    unset($n);
    expect($read())->toBe(1);
});
PHP
status=0
php migration/unit.php "$dest/review.php" "$dest/review" || status=$?
test "$status" = 2
test ! -f "$dest/review/tests.rs"
