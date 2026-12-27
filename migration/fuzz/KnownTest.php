<?php

// Programs that were translated wrong once. `migration/verify-fuzz.sh` compares them with Pest before the
// random ones. Some of them have to fail, at the same place.

use App\Fz\{Box, Crate, Jobs, Maker, NullableSvc, Other, Setter, Six, Point, Svc};
use Illuminate\Support\Fluent;

describe('what was always right', function () {
    test('a closure compared with null', function () { expect(fn () => 1)->not->toEqualCanonicalizing(null)->not->toBeEmpty(); });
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

describe('the actual signature at the call site', function () {
    test('value callback', function () { $s = collect([new Svc])->first(); $n = 0; $s->retry($n, function () use (&$n) { $n++; }); expect($n)->toBe(0); });
    test('value property', function () { $s = collect([new Svc])->first(); $s->total = 3; $s->double($s->total); expect($s->total)->toBe(3); });
    test('value readonly', function () { $s = collect([new Svc])->first(); $p = new Point(1); $s->double($p->x); expect($p->x)->toBe(1); });
    test('value catch', function () { $s = collect([new Svc])->first(); $p = new Point(1); try { $s->double($p->x); $r = 1; } catch (Throwable) { $r = 2; } expect($r)->toBe(2); });
    test('reference callback', function () { $n = 0; (new Other)->retry($n, function () use (&$n) { $n = $n + 5; }); expect($n)->toBe(1); });
    test('reference closure', function () { $f = function (int &$x, $c) { $c(); $x++; }; $n = 1; $g = function () use (&$n) { $n = 10; }; $f($n, $g); expect($n)->toBe(2); });
    test('missing key', function () { $s = collect([new Svc])->first(); $a = ['x' => 1]; $s->double($a['y']); expect($a)->toHaveKey('y'); });
    test('magic property', function () { $m = new Fluent(['n' => 1]); (new Box(1))->bump($m->n, 2); expect($m->n)->toBe(3); });
    test('array access', function () { $c = collect(['n' => 1]); $b = new Box(1); $b->bump($c['n'], 2); expect($c['n'])->toBe(3); });
    test('negative keys', function (array $a) { expect($a)->toHaveCount(2); })->with([[[-1 => 'a', 0 => 'b']]]);
    test('compound index', function () { $i = 0; $a = [7, 8]; $a[$i] += ++$i; expect($a)->toBe([7, 9]); });
    test('static value', function () { $n = 0; Svc::repeat($n, function () use (&$n) { ++$n; }); expect($n)->toBe(0); });
    test('constructor', function () { $n = 0; $m = new Maker($n); expect($n)->toBe(0); });
    test('magic method', function () { $s = collect([new Svc])->first(); $n = 0; $s->magic($n, function () use (&$n) { ++$n; }); expect($n)->toBe(0); });
    test('named variadic', function () { $n = 0; (new Other)->many(first: $n); expect($n)->toBe(0); });
    test('array property', function () { $a = [new Box(1)]; (new Other)->double($a[0]->n); expect($a[0]->n)->toBe(1); });
    test('missing nullable key', function () { $s = collect([new NullableSvc])->first(); $a = ['x' => 1]; $s->double($a['y']); expect($a)->toHaveKey('y'); });
    test('readonly reference', function () { $p = new Point(1); try { (new Other)->double($p->x); } catch (Throwable) { $n = 1; } expect($p->x)->toBe(1); });
    test('named output', function () { $n = 1; (new Box)->bump(by: 2, n: $n); expect($n)->toBe(1); });
    test('same variable twice', function () { $n = 1; $f = function () use (&$n) { $n++; }; (new Other)->many($n, $n); expect($n)->toBe(2); });
    test('constructor in branch', function () { $n = 1; if ($n) { $m = new Maker($n); } expect($n)->toBe(1); });
    test('closure inline', function () { $n = 1; (function (&$n) { $n++; })($n); expect($n)->toBe(1); });
    test('later write', function () { $n = 1; (new Box)->bump($n, ++$n); expect($n)->toBe(3); });
    test('variadic positional', function () { $n = 1; $m = 1; (new Other)->many($n, $m); expect($m)->toBe(1); });
});

test('post increment argument', function () { $s = collect([new Svc])->first(); $n = 1; expect($s->pair($n, $n++))->toBe([2, 1]); });
test('pre increment argument', function () { $s = collect([new Svc])->first(); $n = 1; expect($s->pair($n, ++$n))->toBe([2, 2]); });
test('shift argument', function () { $s = collect([new Svc])->first(); $a = [5, 6]; expect($s->pair($a[0], array_shift($a)))->toBe([6, 5]); });
test('nested argument', function () { $s = collect([new Svc])->first(); $o = new Other; $n = 1; expect($s->pair($n, $o->pair($n, 2)[0]))->toBe([2, 2]); });
test('nullsafe argument', function () { $s = collect([new Svc])->first(); $n = 1; expect($s?->pair($n, ++$n))->toBe([2, 2]); });
test('nullsafe index', function () { $b = new Box(1); if ($b->next?->items[$v = 0] === null) { expect($v)->toBeNull(); } });
test('array callable', function () { $f = [new Other, 'double']; $n = 1; $f($n); expect($n)->toBe(1); });
test('literal argument', function () { $s = collect([new Svc])->first(); $s->double(3); expect($s->total)->toBe(6); });
test('method argument', function () { $s = collect([new Svc])->first(); $b = new Box(3); $s->double($b->total()); expect($s->total)->toBe(6); });
test('native literals', function () { expect(2)->toBeGreaterThan(1)->toEqual(2)->toBeIn([2]); expect(['n' => 2])->toHaveKey('n')->toContain(2); });
test('reference before increment', function () { $o = collect([new Other])->first(); $n = 1; expect($o->pair($n, ++$n))->toBe([3, 2]); expect($n)->toBe(3); });
test('invalid length', function () { expect(2)->toHaveLength(1); });
test('invalid count', function () { expect(fn () => 1)->toHaveCount(2); });
test('invalid container', function () { expect(new Box)->not->toContain(1); });
test('numeric object', function () { expect(new Box)->toBeLessThan(3); });
test('skipped index keeps its value', function () { $v = 7; $b = new Box(1); if ($b->next?->items[$v = 0] === null) { expect($v)->toBe(7); } });
test('unrelated static method', function () { expect(Illuminate\Support\Str::repeat('x', 2))->toBe('xx'); });
test('value loop', function () { $s = collect([new Svc])->first(); $n = 1; for ($i = 0; $i < 10; $i++) { $s->double($n); $n++; } expect([$s->total, $n])->toBe([20, 11]); });
test('reference loop', function () { $s = collect([new Other])->first(); $n = 1; for ($i = 0; $i < 3; $i++) { $s->double($n); $n++; } expect($n)->toBe(15); });

test('interpolated method', function () { $n = 1; $o = new Other; $s = collect([new Svc])->first(); expect($s->pair($n, "{$o->pair($n, 2)[0]}"))->toBe([2, 2]); });
test('interpolated callback', function () { $n = 1; $f = function () use (&$n) { return ++$n; }; $s = collect([new Svc])->first(); expect($s->pair($n, "{$f()}"))->toBe([2, 2]); });
test('heredoc callback', function () {
    $n = 1;
    $f = function () use (&$n) { return ++$n; };
    $s = collect([new Svc])->first();
    expect($s->pair($n, <<<END
    {$f()}
    END))->toBe([2, 2]);
});
test('clone after reference', function () { $o = collect([new Other])->first(); $b = new Box(1); $o->pair($b->n, abs(2)); $c = clone $b; $c->n = 99; expect($b->n)->toBe(99); });
test('copy after reference', function () { $o = collect([new Other])->first(); $a = [1]; $o->pair($a[0], abs(2)); $c = $a; $c[0] = 99; expect($a[0])->toBe(99); });
test('clone after throw', function () { $o = collect([new Other])->first(); $b = new Box(1); try { $o->pair($b->n, abs(42)); } catch (RuntimeException) { $c = clone $b; $c->n = 99; expect($b->n)->toBe(99); } });
test('copy after throw', function () { $o = collect([new Other])->first(); $a = [1]; try { $o->pair($a[0], abs(42)); } catch (RuntimeException) { $c = $a; $c[0] = 99; expect($a[0])->toBe(99); } });
test('later argument throws', function () { $o = collect([new Other])->first(); $b = new Box(1); try { $o->pair($b->n, intdiv(1, 0)); } catch (Throwable) { $c = clone $b; $c->n = 99; expect($b->n)->toBe(99); } });

test('same closure', function () { $f = fn () => 1; expect($f)->toEqual($f); });
test('same closure reordered', function () { $f = fn () => 1; expect(['a'=>1, 'f'=>$f])->toEqual(['f'=>$f, 'a'=>1]); });
test('same closure objects', function () { $f = fn () => 1; expect(new Jobs($f))->toEqual(new Jobs($f)); });
test('application closures', function () { expect(Jobs::make())->toEqual(Jobs::make()); });
test('different app closures', function () { expect(Jobs::make())->not->toEqual(Jobs::other()); });
test('same nested closure matchers', function () {
    $f = fn () => 1;
    expect([$f])->toContainEqual($f);
    expect(new Jobs($f))->toMatchObject(['task'=>$f])->toHaveProperty('task',$f)->toHaveProperties(['task'=>$f]);
    expect(['task'=>$f])->toMatchArray(['task'=>$f]);
    $this->assertEquals($f,$f);
});
test('application nested closures', function () {
    expect(new Jobs(Jobs::make()))->toEqual(new Jobs(Jobs::make()));
    expect([Jobs::make()])->toContainEqual(Jobs::make());
    $this->assertEquals(Jobs::make(),Jobs::make());
});

test('throw expectation', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    expect(fn () => $o->pair($b->n, intdiv(1, 0)))->toThrow(DivisionByZeroError::class);
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('earlier closure', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    $f = fn () => $o->pair($b->n, intdiv(1, 0));
    try { $f(); } catch (Throwable) {}
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('rescued closure', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    rescue(fn () => $o->pair($b->n, intdiv(1, 0)), null, false);
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('outer reference', function () {
    $o = collect([new Other])->first(); $b = new Box(1); $d = new Box(2);
    $o->pair($b->n, rescue(fn () => $o->pair($d->n, intdiv(1, 0)), 2, false));
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('finally clone', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    $f = function () use ($o, $b) {
        try { return $o->pair($b->n, intdiv(1, 0)); }
        finally { $c = clone $b; $c->n = 99; }
    };
    expect($f)->toThrow(DivisionByZeroError::class);
    expect($b->n)->toBe(99);
});
test('earlier function', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    $f = function () use ($o, $b) { $o->pair($b->n, intdiv(1, 0)); };
    try { $f(); } catch (Throwable) {}
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('rescued function', function () {
    $o = collect([new Other])->first(); $b = new Box(1);
    rescue(function () use ($o, $b) { $o->pair($b->n, intdiv(1, 0)); }, null, false);
    $c = clone $b; $c->n = 99; expect($b->n)->toBe(99);
});
test('repeated property', function () { $o = collect([new Other])->first(); $b = new Box(1); $o->both($b->n, $b->n); expect($b->n)->toBe(2); });
test('repeated element', function () { $o = collect([new Other])->first(); $a = [1]; $o->both($a[0], $a[0]); expect($a[0])->toBe(2); });
test('known property', function () { $b = new Box(1); (new Other)->both($b->n, $b->n); expect($b->n)->toBe(2); });
test('known element', function () { $a = [1]; (new Other)->both($a[0], $a[0]); expect($a[0])->toBe(2); });

test('static repeated element', function () { $v = [1]; \App\Fz\Probe::change($v[0], $v[0]); expect($v[0])->toBe(2); });
test('static repeated property', function () { $v = (object)['n' => 1]; \App\Fz\Probe::change($v->n, $v->n); expect($v->n)->toBe(2); });
test('static index changes', function () { $v = [1, 2]; $i = 0; \App\Fz\Probe::write($v[$i], $i); expect($v[0])->toBe(1); });
test('false key', function (array $a) { expect($a)->toBe([1=>1,0=>2,2=>3]); })->with([[[1 => 1, false => 2, 2 => 3]]]);
test('true key', function (array $a) { expect($a)->toBe([0=>1,1=>3]); })->with([[[0=>1, true=>2, 1=>3]]]);
test('null key', function (array $a) { expect($a)->toBe([''=>3,0=>2]); })->with([[[null=>1, 0=>2, ''=>3]]]);
test('float key', function (array $a) { expect($a)->toBe([2=>3,0=>2]); })->with([[[2.0=>1, 0=>2, '2'=>3]]]);
test('numeric key', function (array $a) { expect($a)->toBe([1=>3,'01'=>2]); })->with([[['1'=>1, '01'=>2, 1=>3]]]);

test('reference creates key before count', function () { $o = new Other; $a = ['x' => 1]; $o->set($a['y'], count($a)); expect($a['y'])->toBe(1); });
test('reference before shift', function () { $o = new Other; $a = [5, 6]; expect($o->pair($a[0], array_shift($a)))->toBe([7, 5]); expect($a)->toBe([7]); });
test('static reference before count', function () { $a = ['x' => 1]; Setter::put($a['y'], count($a)); expect($a['y'])->toBe(1); });
test('constructor reference before count', function () { $a = ['x' => 1]; new Setter($a['y'], count($a)); expect($a['y'])->toBe(1); });
test('closure reference before count', function () { $f = function (&$a, $b) { $a = $b; }; $a = ['x' => 1]; $f($a['y'], count($a)); expect($a['y'])->toBe(1); });
test('nested reference before count', function () { $a = [['x' => 1]]; Setter::put($a[0]['y'], count($a[0])); expect($a[0]['y'])->toBe(1); });

test('arrow counts new key', function () { $o = new Six; $a = ['x'=>1]; $o->run($a['y'], fn () => count($a)); expect($a['y'])->toBe(1); });
test('arrow reads increment', function () { $o = new Six; $a = [5,6]; expect($o->bumpRun($a[0], fn () => $a[0]))->toBe(5); });
test('capture counts new key', function () { $a = ['x'=>1]; (new Six)->run($a['y'], function () use ($a) { return count($a); }); expect($a['y'])->toBe(1); });
test('capture reads increment', function () { $a = [5,6]; expect((new Six)->bumpRun($a[0], function () use ($a) { return $a[0]; }))->toBe(5); });
test('nested arrow capture', function () { $a = [[5]]; expect((new Six)->bumpRun($a[0][0], fn () => (fn () => $a[0][0])()))->toBe(5); });
test('nested element capture', function () { $a = [['x'=>1]]; (new Six)->run($a[0]['y'], fn () => count($a[0])); expect($a[0]['y'])->toBe(1); });
test('local closure capture', function () { $f = function (&$r, $cb) { $r = $cb(); }; $a = ['x'=>1]; $f($a['y'], fn () => count($a)); expect($a['y'])->toBe(1); });
test('static arrow capture', function () { $a = ['x'=>1]; Six::srun($a['y'], fn () => count($a)); expect($a['y'])->toBe(1); });
test('property before count', function () { $b = new stdClass; $b->x = 1; (new Six)->put($b->y, count(get_object_vars($b))); expect($b->y)->toBe(1); });
test('array after new key', function () { $a = ['x'=>1]; expect((new Six)->size($a['y'], $a))->toBe(2); });
test('array after increment', function () { $a = [5,6]; expect((new Six)->bumpRead($a[0], $a))->toBe(6); });
test('array after nested key', function () { $a = [['x'=>1]]; expect((new Six)->nestedSize($a[0]['y'], $a))->toBe(2); });
test('reference capture after key', function () { $a = ['x'=>1]; (new Six)->run($a['y'], function () use (&$a) { return count($a); }); expect($a['y'])->toBe(2); });
test('unrelated capture after key', function () { $a = ['x'=>1]; $n = 9; (new Six)->run($a['y'], fn () => $n); expect($a['y'])->toBe(9); });

test('copy before loop append', function () {
    $items = [3, 4]; $log = [];
    foreach ($items as $item) {
        $copy = $items;
        $items[] = 18;
        $log[] = $copy;
    }
    expect($log)->toBe([[3, 4, 18], [3, 4, 18, 18]]);
});

test('collection put', function () { $b = ['k'=>'x']; $c = collect(); $c->put($b['k'], count([1])); expect($c->get('x'))->toBe(1); });
test('collection factory put', function () { $b = ['k'=>'x']; expect(\Illuminate\Support\Collection::make()->put($b['k'], count([1]))->get('x'))->toBe(1); });
test('extract after key', function () { $a = []; (new Six)->put($a['y'], extract(['a'=>[]])); expect($a)->toBe(['y'=>1]); });
test('defined vars after key', function () { $a = []; (new Six)->put($a['y'], count(get_defined_vars()['a'])); expect($a['y'])->toBe(0); });
test('collection reassigned', function () { $c = collect(); $c = collect([new Six])->first(); $a = []; $c->put($a['y'], count($a)); expect($a['y'])->toBe(0); });
test('date factory', function () { $d = DateTime::createFromImmutable(new DateTimeImmutable); $a = [12]; expect($d->setTime($a[0], count([1]))->format('H:i'))->toBe('12:01'); });

// The same Rust local number can be assigned again in a different scope.
// The sizes of the collections align those numbers in the two ternary arms
// and in the test and its separately emitted recursive helper.
describe('factory binding in cleanup', function () {
    afterEach(function () {
        $c = collect([new Six])->first();
        $a = ['y'=>0];
        $c->put($a['y'], count($a));
        expect($a['y'])->toBe(0);
    });
    test('reused local', function () { $c = collect(); expect(true)->toBeTrue(); });
});

describe('factory binding before a missing key', function () {
    afterEach(function () {
        $c = collect([new Six])->first();
        $a = [];
        $c->put($a['y'], count($a));
        expect($a['y'])->toBe(0);
    });
    test('reused local', function () { $c = collect(); expect(true)->toBeTrue(); });
});

test('factory in the other ternary arm', function () {
    $a = ['y'=>0];
    $x = false ? get_class($c = collect([new Six, new Six]))
        : [get_class($c = collect([new Six])->first()), $c->put($a['y'], count($a))];
    expect($a['y'])->toBe(0);
});

trait FactorySlotProbe
{
    public function probeSlot($depth)
    {
        $c = collect([new Six])->first();
        $a = ['y'=>0];
        $c->put($a['y'], count($a));
        expect($a['y'])->toBe(0);
        return $depth ? $this->probeSlot($depth - 1) : $a['y'];
    }
}
uses(FactorySlotProbe::class);
test('factory outside a recursive helper', function () {
    $c = collect([new Six, new Six, new Six, new Six]);
    expect($this->probeSlot(1))->toBe(0);
});

describe('the expected predicate in a failure', function () {
    test('true', function () { expect(false)->toBeTrue(); });
    test('false', function () { expect(true)->toBeFalse(); });
    test('null', function () { expect(false)->toBeNull(); });
    test('truthy', function () { expect(0)->toBeTruthy(); });
    test('falsy', function () { expect(1)->toBeFalsy(); });
    test('type', function () { expect(1)->toBeString(); });
    test('negated', function () { expect(true)->not->toBeTrue(); });
});
