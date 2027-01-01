<?php

use App\Models\SealedMeter;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Context;

// What a test keeps in the context, which a listener of a model reads.
uses(RefreshDatabase::class);

it('updates a model whose listener finds nothing in the context', function () {
    $meter = SealedMeter::create(['name' => 'one']);

    expect($meter->update(['name' => 'two']))->toBeTrue()
        ->and($meter->fresh()->name)->toBe('two');
});

it('keeps a model as it was while the context seals it', function () {
    $meter = SealedMeter::create(['name' => 'one']);
    $free = SealedMeter::create(['name' => 'free']);
    Context::add('sealing', true);

    expect($meter->update(['name' => 'two']))->toBeFalse()
        ->and($meter->fresh()->name)->toBe('one')
        ->and($free->update(['name' => 'two']))->toBeTrue();

    Context::forget('sealing');
    expect($meter->update(['name' => 'three']))->toBeTrue();
});

it('reads what it keeps in the context', function () {
    Context::add(['one' => 1, 'none' => null]);
    Context::addIf('one', 2);
    Context::addIf('two', 2);
    Context::addHidden('three', 3);

    expect(Context::get('one'))->toBe(1)
        ->and(Context::get('two'))->toBe(2)
        ->and(Context::get('three'))->toBeNull()
        ->and(Context::getHidden('three'))->toBe(3)
        ->and(Context::has('none'))->toBeTrue()
        ->and(Context::get('none', 'other'))->toBe('other')
        ->and(Context::get('four', fn () => 'made'))->toBe('made')
        ->and(Context::missing('four'))->toBeTrue()
        ->and(Context::pull('one'))->toBe(1)
        ->and(Context::has('one'))->toBeFalse();
});
