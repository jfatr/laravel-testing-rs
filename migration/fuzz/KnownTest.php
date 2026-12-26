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

describe('what an expression writes on some paths', function () {
    test('after and', function () { $v = 1; $r = true && ($v = 5) > 2; expect($v)->toBe(5); $r = false && ($v = 7) > 2; expect($v)->toBe(5); });
    test('after a coalesce', function () { $v = 1; $n = null; $r = $n ?? $v++; expect([$r, $v])->toBe([1, 2]); });
    test('and by reference, of an object that can be null', function () { $n = 1; $b = new Box(1); $b?->bump($n, 2); $b?->maybe(true)->bump($n); $b->next?->bump($n); $b->next?->maybe(true)->bump($n); expect($n)->toBe(4); });
    test('and by reference, in the condition of a loop', function () { $l = [1, 2, 3]; $b = new Box(1); $s = 0; while (count($l) > 1 && ($x = $b->take($l)) !== null) { $s += $x; } expect($s)->toBe(3); expect($l)->toBe([3]); });
    test('in an arm of match', function () { $v = 1; $r = match (true) { $v > 0 => $v++, default => 9 }; expect([$r, $v])->toBe([1, 2]); $r = match (true) { $v > 5 => 3, default => $v = 9 }; expect([$r, $v])->toBe([9, 9]); });
    test('in an argument of a nullsafe call', function () { $v = 1; $b = new Box(1); $r = $b->next?->add($v++); expect([$r, $v])->toBe([null, 1]); $r = $b->maybe(true)?->add($v++)->n; expect([$r, $v])->toBe([2, 2]); });
    test('with a function that changes its argument', function () { $l = [1, 2, 3]; $r = true && array_shift($l); expect($l)->toBe([2, 3]); $r = null ?? array_pop($l); expect([$r, $l])->toBe([3, [2]]); });
    test('in a closure that captures the variable', function () { $n = 1; $f = function (int $x) use ($n) { $r = $n > 0 && $n++; return $n + $x; }; expect([$f(1), $f(1), $n])->toBe([3, 3, 1]); });
    test('in the condition of elseif', function () { $x = 0; if (false) { $x = 3; } elseif (($x = 4) > 1) { $y = 2; } else { $x += 10; } expect($x)->toBe(4); if (max($x = 1, 0) > 0) { $y = $x; } expect($x)->toBe(1); });
    test('in the condition that ends a loop', function () { $x = 0; while (($x = $x + 2) < 7) { $y = $x; } expect($x)->toBe(8); $l = []; while ($x-- > 5) { $l[] = $x; } expect([$x, $l])->toBe([4, [7, 6, 5]]); });
    test('in the condition that ends a loop, compared with the value before it', function () {
        $x = 0;
        while (($x = $x + 2) < 7) { $y = $x; }
        expect($x)->toBe(6);
    });
    test('in the condition of a loop, for the first time', function () { $l = [1, 2]; $s = 0; while (($x = array_shift($l)) !== null) { $s += $x; } expect([$s, $x])->toBe([3, null]); });
    test('for the same condition', function () { $f = fn () => 3; if ($f() > 2 && ($v = 4) > 3) { expect($v)->toBe(4); } $q = $f() && ($z = 5) ? $z : 0; expect($q)->toBe(5); });
    test('in the body of do, for the first time', function () { $i = 0; do { $n = 1; $r = $i > 0 && $n++; } while (++$i < 2); expect($n)->toBe(2); });
});

describe('the order of PHP', function () {
    test('a variable is read when the operator runs', function () { $v = 2; $r = $v + ++$v; expect($r)->toBe(6); $r = $v < ++$v; expect($r)->toBeFalse(); });
    test('the variable of a key is read after the value', function () { $x = 2; $r = [$x => $x++, 'z' => $x]; expect($r)->toBe([3 => 2, 'z' => 3]); });
    test('the variable of a key, with what a reader expects', function () {
        $x = 2;
        $r = [$x => $x++, 'z' => $x];
        expect($r)->toBe([2 => 2, 'z' => 3]);
    });
    test('the variable of an index is read after the value', function () { $i = 0; $a = [7, 8, 9]; $a[$i] = ++$i; expect($a)->toBe([7, 1, 9]); $a[$i++] = $i; expect($a)->toBe([7, 2, 9]); });
    test('a break leaves do without its condition', function () { $l = []; $i = 0; do { if ($i === 2) break; $l[] = $i; } while (++$i < 4); expect([$l, $i])->toBe([[0, 1], 2]); });
    test('a break leaves do without its condition, compared with the wrong value', function () {
        $i = 0;
        do { if ($i === 2) break; } while (++$i < 4);
        expect($i)->toBe(3);
    });
});

describe('an Error of PHP', function () {
    test('reaches the catch of the test', function () { $l = []; $p = new Point(1); $b = new Box(1); try { $p->x = 2; } catch (Error $e) { $l[] = $e->getMessage(); } try { $b->nope(); } catch (Error $e) { $l[] = $e::class; } expect($l)->toBe(['Cannot modify readonly property App\Fz\Point::$x', 'Error']); });
    test('of a division by zero', function () { $l = []; try { $x = intdiv(1, 0); } catch (DivisionByZeroError $e) { $l[] = $e->getMessage(); } expect($l)->toBe(['Division by zero']); });
    test('of a match without a case', function () { $l = []; $b = new Box(1); try { $l[] = match ($b->tag) { 'y' => 2 }; } catch (UnhandledMatchError $e) { $l[] = $e->getMessage(); } expect($l)->toBe(['Unhandled match case of type string']); });
    test('without a catch', function () {
        $b = new Box(1);
        $r = match (true) { $b->n > 4 => 2, $b->n > 3 => 5 };
        expect($r)->toBe(2);
    });
    test('that is another exception than the expected one', function () {
        expect(fn () => (new Box(2))->check(9))->toThrow(LogicException::class);
    });
});

describe('what runs in PHP', function () {
    test('compact in a loop within another', function () { $n = 4; $l = []; for ($i = 0; $i < 2; $i++) { foreach ([1, 2] as $x) { $l[] = compact('n') + ['x' => abs($x) + max($i, 0) + min($x, 9)]; } } expect($l[3])->toBe(['n' => 4, 'x' => 5]); });
    test('a pipe in a loop within another', function () { $l = []; $b = new Box(2); for ($i = 0; $i < 2; $i++) { foreach ([1, 2] as $x) { $l[] = $b->check($x) + abs($i); $l[] = match (true) { $x > 1 => (string) ($i * 3 % 97 |> (fn (int $p) => $p * 2) |> (fn ($p) => $p - 1)), default => $b->label() }; } } expect($l)->toBe([2, 'box:2', 4, '-1', 3, 'box:2', 5, '5']); });
    test('a loop within another that an exception ends', function () { $l = []; try { foreach ([1, 2] as $x) { foreach ([3, 0] as $y) { $l[] = abs($x) + max($y, 1) + min(1, $y); $l[] = intdiv(6, $y); } } } catch (Throwable $e) { $l[] = $e->getMessage(); } expect($l)->toBe([5, 2, 2, 'Division by zero']); });
    test('a loop within another that an exception ends, compared with the value before it', function () {
        $l = [];
        try { foreach ([1, 2] as $x) { foreach ([3, 0] as $y) { $l[] = abs($x) + max($y, 1) + min(1, $y); $l[] = $x % $y; } } } catch (Throwable $e) { $l[] = 'end'; }
        expect($l)->toBe(['end']);
    });
    test('a float in a text', function () { $s = 0 . 1.5 . true . null . 2.0; expect($s)->toBe('01.512'); });
    test('a compound write in an object that nothing else uses', function () { foreach ([[1, 'a']] as [$e, $k]) { $b = new Box($e, sprintf('%03d', 7)); $b->tag .= $k; } expect($k)->toBe('a'); });
    test('the name of a row with keys', function (array $a) { expect($a)->toBe(['a' => 0, 'd' => 2]); })->with([[['a' => -1, ...['a' => 0, 'd' => 2]]]]);
    test('a property of an object that nothing else uses', function () { $v = 1; collect([2, -2])->each(function (int $x) use (&$v) { $b = new Box(tag: 'a', n: $x); $b->items = [9, 1]; $v += $x; }); expect($v)->toBe(1); });
});
