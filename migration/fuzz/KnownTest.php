<?php

// Programs that were translated wrong once. `migration/verify-fuzz.sh` compares them with Pest before the
// random ones. Some of them have to fail, at the same place.

use App\Fz\{Box, Crate, Point};

describe('what was always right', function () {
    test('a loop with jumps', function () { $l = []; foreach ([1, 2, 3, 4] as $k => $v) { if ($v === 2) continue; if ($v === 4) break; $l[] = "$k:$v"; } expect($l)->toBe(['0:1', '2:3']); });
    test('a check that has to fail', function () {
        $n = 1;
        $f = function () use (&$n) { return ++$n; };
        $f();
        expect($n)->toBe(1);
    });
});

describe('what a method writes by reference', function () {
    test('of an object of unknown class', function () { $n = 1; $b = Box::make(1); $b->bump($n, 2); expect($n)->toBe(3); });
    test('of a static method', function () { $n = 1; $m = 2; Box::swap($n, $m); expect([$n, $m])->toBe([2, 1]); });
    test('of a parent', function () { $n = 1; $b = new Crate(1); $b->bump($n, 2); expect($n)->toBe(3); });
    test('in a condition that runs', function () { $n = 1; $b = new Box(1); $r = true && $b->bump($n, 2); expect($n)->toBe(3); expect($r)->toBeFalse(); });
    test('in a condition that does not run', function () { $n = 1; $b = new Box(1); $r = false && $b->bump($n, 2); expect($n)->toBe(1); });
    test('in a condition, compared with the wrong value', function () {
        $n = 1;
        $b = new Box(1);
        if ($n > 0 && $b->bump($n, 1)) $b->add();
        expect($n)->not->toBe(2);
    });
    test('of an object of unknown class, compared with the value before the call', function () {
        $n = 1;
        $b = Box::make(1);
        $b->bump($n, 2);
        expect($n)->toBe(1);
    });
    test('in a branch, compared with the wrong value', function () {
        $n = 1;
        $b = new Box(1);
        if ($n > 0) { $b->bump($n, 2); }
        expect($n)->not->toBe(3);
    });
    test('in a branch', function () { $n = 1; $b = new Box(1); if ($n > 0) { $b->bump($n, 2); } expect($n)->toBe(3); $r = $n > 0 ? $b->bump($n, 1) : null; expect($n)->toBe(4); });
    test('in a loop', function () { $n = 1; $b = new Box(1); foreach ([1, 2] as $i) { $b->bump($n, $i); } expect($n)->toBe(4); });
    test('to a variable that a closure shares', function () { $n = 1; $b = new Box(1); $f = function () use (&$n) { $n++; }; $b->bump($n, 2); $f(); expect($n)->toBe(4); });
    test('of a mock', function () {
        $n = 1;
        $m = Mockery::mock(Box::class, [3])->makePartial();
        $m->bump($n, 2);
        expect($n)->toBe(3);
        $m->shouldReceive('check')->andReturnUsing(fn (int $x) => $x);
        $m->shouldReceive('take')->once()->passthru();
        $l = [4, 5];
        expect([$m->check(1) + $m->take($l), $l])->toBe([5, [5]]);
        $m->shouldReceive('bump')->andReturnUsing(function (&$n) { $n = 9; return true; });
        expect($m->bump($n))->toBeTrue()->and($n)->toBe(9);
    });
    test('to an entry and a property', function () { $a = ['n' => 1]; $p = new Box(4); $b = new Box(1); $b->bump($a['n'], 2); $b->bump($p->n, 2); expect([$a['n'], $p->n])->toBe([3, 6]); });
    test('to a variable that a loop writes later', function () { $n = 2; $b = new Box(1); $b->bump($n); $l = []; foreach ([1, 2] as $e) { $f = fn () => $n; $n = 8; $l[] = $f(); } expect($l)->toBe([3, 8]); });
    test('to a variable that a loop has', function () { $n = 2; $b = new Box(1); $b->bump($n); foreach ([] as $n) { } expect($n)->toBe(3); });
    test('before an exception', function () { $n = 0; $f = function (int &$n, bool $t) { $n = 5; if ($t) throw new LogicException('x'); }; try { $f($n, false); $n++; $f($n, true); $n = 100; } catch (LogicException) { $n++; } expect($n)->toBe(6); });
});
