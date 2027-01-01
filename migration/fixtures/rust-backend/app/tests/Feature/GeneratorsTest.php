<?php

use App\Enums\Plan;

final class Series
{
    public array $log = [];

    public static function cases(): iterable
    {
        yield 'free' => [Plan::Free, 'free'];
        yield 'team' => [Plan::Team, 'team'];
    }

    public static function keys(): Generator
    {
        yield 5 => 'a';
        yield 'b';
        yield 'x' => 'c';
        yield 'd';
    }

    public static function twice(): Generator
    {
        yield from [1, 2];
        yield 3;
        yield from [4];
    }

    public function loud(): Generator
    {
        $this->log[] = 'a';
        yield 1;
        $this->log[] = 'b';
        yield 2;
    }

    public static function none(): Generator
    {
        return 3;
        yield 1;
    }

    public static function some(int $n): Generator
    {
        for ($i = 1; $i <= $n; $i++) {
            yield $i * 2;
        }
    }

    public static function nested(): Generator
    {
        yield from self::some(2);
        yield 9;
    }

    public static function plain(): string
    {
        return 'plain';
    }
}

it('calls what goes beside a generator', fn () => expect(Series::plain())->toBe('plain'));

it('walks the rows of a generator', function () {
    foreach (Series::cases() as $name => [$plan, $value]) {
        expect($plan)->toBeInstanceOf(Plan::class)->and($plan->value)->toBe($value)->and($name)->toBe($value);
    }
});

it('counts the keys as PHP does', function () {
    expect(iterator_to_array(Series::keys()))->toBe([5 => 'a', 6 => 'b', 'x' => 'c', 7 => 'd']);
});

it('keeps the last of the keys that come twice', function () {
    expect(iterator_to_array(Series::twice()))->toBe([0 => 4, 1 => 2])
        ->and(iterator_to_array(Series::twice(), false))->toBe([1, 2, 3, 4])
        ->and(iterator_count(Series::twice()))->toBe(4)
        ->and(iterator_to_array(Series::nested(), false))->toBe([2, 4, 9]);
});

it('knows a generator from an array', function () {
    expect(Series::keys())->toBeInstanceOf(Traversable::class)->toBeInstanceOf(Generator::class)
        ->and(is_array(Series::keys()))->toBeFalse()
        ->and(iterator_to_array(Series::none()))->toBe([]);
});

it('runs a generator when something walks it', function () {
    $rows = new Series;
    $rows->loud();
    expect($rows->log)->toBe([])
        ->and(iterator_to_array($rows->loud()))->toBe([1, 2])
        ->and($rows->log)->toBe(['a', 'b']);
});

it('spreads and collects a generator', function () {
    expect([...Series::some(2)])->toBe([2, 4])->and(collect(Series::some(2))->sum())->toBe(6);
});
