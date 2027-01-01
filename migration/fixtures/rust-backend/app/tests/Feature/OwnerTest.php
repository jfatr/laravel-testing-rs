<?php

use App\Models\Item;
use App\Models\Letter;
use App\Models\Notice;
use App\Models\Owner;
use App\Models\Parcel;
use App\Models\Shelf;
use App\Models\Stamp;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(RefreshDatabase::class);

it('gives a row the one of any model that it is about', function () {
    $stamp = Stamp::create(['name' => 'first']);
    $shelf = Shelf::create(['name' => 'hall']);

    $notice = new Notice(['title' => ['es' => 'Aviso']]);
    $notice->about()->associate($stamp);
    $notice->save();
    expect($notice->fresh()->about_type)->toBe(Stamp::class)
        ->and($notice->fresh()->about_id)->toBe($stamp->id)
        ->and($notice->fresh()->about->name)->toBe('first');

    $notice->about()->associate($shelf)->save();
    expect($notice->fresh()->about_type)->toBe(Shelf::class)
        ->and($notice->fresh()->about->name)->toBe('hall');

    $notice->about()->associate(null)->save();
    expect($notice->fresh()->about_type)->toBeNull()
        ->and($notice->fresh()->about_id)->toBeNull();
});

it('has the owner that it was given, saved or not', function () {
    $ann = Owner::create(['name' => 'ann']);
    $bob = Owner::create(['name' => 'bob']);

    $letter = new Letter;
    $letter->about()->associate(new Owner(['name' => 'new']));
    expect($letter->relationLoaded('about'))->toBeTrue()
        ->and($letter->about->name)->toBe('new')
        ->and($letter->about_id)->toBeNull();

    $ann->name = 'changed';
    $letter->about()->associate($ann)->save();
    expect($letter->about->name)->toBe('changed')
        ->and($letter->fresh()->about->name)->toBe('ann');

    // One that was read before gives its place.
    $letter = $letter->fresh()->load('about');
    $letter->about()->associate($bob);
    expect($letter->about->name)->toBe('bob');

    $letter->about()->associate(null);
    expect($letter->about)->toBeNull()
        ->and($letter->relationLoaded('about'))->toBeTrue();
    $ann->refresh();

    $item = new Item(['name' => 'one']);
    $item->owner()->associate(new Owner(['name' => 'new']));
    expect($item->relationLoaded('owner'))->toBeTrue()
        ->and($item->owner->name)->toBe('new')
        ->and($item->owner_id)->toBeNull();

    $ann->name = 'changed';
    $item->owner()->associate($ann)->save();
    expect($item->owner->name)->toBe('changed')
        ->and($item->fresh()->owner->name)->toBe('ann');

    // One that was read before gives its place.
    $item = $item->fresh()->load('owner');
    $item->owner()->associate($bob);
    expect($item->owner->name)->toBe('bob');

    $item->owner()->associate(null);
    expect($item->owner)->toBeNull()
        ->and($item->relationLoaded('owner'))->toBeTrue();
    $ann->refresh();

    // A key says no more than which one it is.
    $item = Item::create(['name' => 'two', 'owner_id' => $ann->id])->load('owner');
    $item->owner()->associate($bob->id);
    expect($item->relationLoaded('owner'))->toBeFalse()
        ->and($item->owner->name)->toBe('bob');
});

it('has nothing of $with loaded in a model that no query gave', function () {
    $ann = Owner::create(['name' => 'ann']);
    $new = new Parcel(['name' => 'one', 'owner_id' => $ann->id]);

    expect($new->relationLoaded('owner'))->toBeFalse()
        ->and($new->toArray())->not->toHaveKey('owner');
    $new->save();
    expect($new->relationLoaded('owner'))->toBeFalse()
        ->and(Parcel::create(['name' => 'two', 'owner_id' => $ann->id])->relationLoaded('owner'))->toBeFalse()
        ->and($new->replicate()->relationLoaded('owner'))->toBeFalse()
        ->and($new->owner->name)->toBe('ann')
        ->and($new->relationLoaded('owner'))->toBeTrue()
        ->and($new->toArray())->toHaveKey('owner');
});
