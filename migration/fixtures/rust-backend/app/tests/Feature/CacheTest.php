<?php

use App\Enums\Mood;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Cache;

it('keeps values for the application', function () {
    expect(Cache::put('label', 'one', 60))->toBeTrue()
        ->and(Cache::get('label'))->toBe('one')
        ->and(Cache::get('none'))->toBeNull()
        ->and(Cache::get('none', 'other'))->toBe('other')
        ->and(Cache::get('none', fn () => 7))->toBe(7)
        ->and(Cache::has('label'))->toBeTrue()
        ->and(cache()->get('label'))->toBe('one');

    $value = ['z' => 1, 'a' => [1.5, 2.0, true, null], '7' => ['ñ' => 'é'], 'none' => []];
    Cache::forever('list', $value);
    expect(Cache::get('list'))->toBe($value)
        ->and(Cache::pull('list'))->toBe($value)
        ->and(Cache::get('list'))->toBeNull();
});

it('forgets what has lived its time', function () {
    $this->freezeSecond();
    Cache::put('short', 1, 30);
    Cache::put('dated', 2, now()->addMinutes(2));
    Cache::put('past', 3, now()->subMinute());
    Cache::put('kept', 4);

    expect(Cache::get('past'))->toBeNull()
        ->and(Cache::add('short', 9, 30))->toBeFalse();
    $this->travel(31)->seconds();
    expect(Cache::get('short'))->toBeNull()
        ->and(Cache::get('dated'))->toBe(2)
        ->and(Cache::add('short', 9, 30))->toBeTrue();
    $this->travel(2)->minutes();
    expect(Cache::get('dated'))->toBeNull()
        ->and(Cache::get('kept'))->toBe(4);
});

it('forgets a value that is given no time', function () {
    expect(Cache::put('gone', 1, 0))->toBeFalse()
        ->and(Cache::put('gone', 1, now()->subMinute()))->toBeFalse()
        ->and(Cache::put('gone', 1, 60))->toBeTrue()
        ->and(Cache::put('gone', 2, -5))->toBeTrue()
        ->and(Cache::has('gone'))->toBeFalse()
        ->and(Cache::remember('gone', 0, fn () => 7))->toBe(7)
        ->and(Cache::has('gone'))->toBeFalse();
});

it('makes a value once', function () {
    $made = 0;
    $make = function () use (&$made) {
        return 'made '.++$made;
    };

    expect(Cache::remember('once', 60, $make))->toBe('made 1')
        ->and(Cache::remember('once', 60, $make))->toBe('made 1')
        ->and(Cache::rememberForever('ever', $make))->toBe('made 2')
        ->and(Cache::get('ever'))->toBe('made 2');
});

it('gives back what the test kept', function () {
    $rows = collect(['a' => 1, 'b' => 2]);
    Cache::put('rows', $rows, 60);
    Cache::put('list', ['a' => 1, 'b' => 2], 60);
    Cache::put('both', ['rows' => collect([3, 4]), 'list' => [3, 4], 'mood' => Mood::Bad], 60);
    Cache::put('mood', Mood::Good, 60);
    Cache::put('word', 'good', 60);

    expect(Cache::get('rows'))->toBeInstanceOf(Collection::class)
        ->and(Cache::get('rows')->all())->toBe(['a' => 1, 'b' => 2])
        ->and(Cache::get('rows') instanceof Collection)->toBeTrue()
        ->and(Cache::get('rows'))->toHaveCount(2)
        ->and(Cache::get('list'))->toBe(['a' => 1, 'b' => 2])
        ->and(Cache::get('list'))->toBeArray()
        ->and(Cache::get('list') instanceof Collection)->toBeFalse()
        ->and(Cache::get('both')['rows'])->toBeInstanceOf(Collection::class)
        ->and(Cache::get('both')['list'])->toBe([3, 4])
        ->and(Cache::get('both')['mood'])->toBe(Mood::Bad)
        ->and(Cache::get('mood'))->toBe(Mood::Good)
        ->and(Cache::get('word'))->toBe('good')
        ->and(Cache::pull('rows'))->toBeInstanceOf(Collection::class)
        ->and(Cache::get('rows', collect([5])))->toBeInstanceOf(Collection::class)
        ->and(Cache::get('rows', [5]))->toBe([5]);
});

it('makes a collection once', function () {
    $made = Cache::remember('made', 60, fn () => collect([1, 2]));
    $again = Cache::remember('made', 60, fn () => [9]);
    $list = Cache::rememberForever('plain', fn () => [1, 2]);

    expect($made)->toBeInstanceOf(Collection::class)
        ->and($again)->toBeInstanceOf(Collection::class)
        ->and($again->all())->toBe([1, 2])
        ->and($list)->toBe([1, 2])
        ->and(Cache::get('plain'))->toBe([1, 2]);
});

it('reads from what the application kept', function () {
    Cache::put('plates', ['one' => 'old'], 60);
    $this->postJson('/api/plates')->assertOk();

    expect(Cache::has('plates'))->toBeTrue()
        ->and(Cache::get('plates')['one'])->toBe('A1')
        ->and(Cache::get('plates')['two'])->toBe('B2');
});
