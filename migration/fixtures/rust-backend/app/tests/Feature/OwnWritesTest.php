<?php

use App\Models\Chore;
use App\Models\Keeper;
use App\Models\Postmark;
use App\Models\Seal;
use App\Models\Stamp;
use Illuminate\Support\Facades\DB;

function noted(string $table, string $name): string
{
    return DB::table($table)->where('name', $name)->value('log');
}

it('writes a new row with the save() of its model', function () {
    Keeper::create(['name' => 'made']);
    Keeper::factory()->create(['name' => 'of a factory']);
    Keeper::factory()->afterMaking(fn (Keeper $keeper) => $keeper->score++)->create(['name' => 'after making']);
    Keeper::factory()->createQuietly(['name' => 'quiet factory']);
    Keeper::firstOrCreate(['name' => 'first']);
    Keeper::updateOrCreate(['name' => 'update'], ['score' => 2]);
    $keeper = new Keeper(['name' => 'quiet']);

    expect($keeper->saveQuietly())->toBeTrue()
        ->and(DB::table('owners')->orderBy('id')->pluck('log', 'name')->all())
        ->toBe(['made' => 's', 'of a factory' => 's', 'after making' => 's', 'quiet factory' => 's', 'first' => 's', 'update' => 's', 'quiet' => 's'])
        ->and(DB::table('owners')->where('name', 'after making')->value('score'))->toBe(2);
});

it('writes a row that is there with the save() of its model', function () {
    $keeper = Keeper::create(['name' => 'Ann']);
    $keeper->save();
    expect(noted('owners', 'Ann'))->toBe('ss');
    $keeper->saveQuietly();
    $keeper->update(['score' => 2]);
    $keeper->updateQuietly(['score' => 3]);
    expect(noted('owners', 'Ann'))->toBe('sssss');
    $keeper->touch();
    Keeper::updateOrCreate(['name' => 'Ann'], ['score' => 4]);
    expect(noted('owners', 'Ann'))->toBe('sssssss')
        ->and($keeper->fresh()->score)->toBe(4);

    // Eloquent saves no model here.
    Keeper::query()->whereKey($keeper->id)->update(['score' => 5]);
    expect(noted('owners', 'Ann'))->toBe('sssssss');
});

it('writes the rows of a relation with the save() of their model', function () {
    $keeper = Keeper::create(['name' => 'Ann']);
    $chore = $keeper->chores()->save(new Chore(['name' => 'one']));
    $keeper->chores()->saveMany([new Chore(['name' => 'two'])]);
    $keeper->chores()->create(['name' => 'three']);
    expect(DB::table('items')->orderBy('id')->pluck('log', 'name')->all())->toBe(['one' => 's', 'two' => 's', 'three' => 's'])
        ->and($chore->owner_id)->toBe($keeper->id);

    $chore->delete();
    $chore->restore();
    expect(noted('items', 'one'))->toBe('ss')
        ->and($chore->fresh()->trashed())->toBeFalse();
});

it('deletes a row with the delete() of its model', function (string $method) {
    $keeper = Keeper::create(['name' => 'Ann']);
    $keeper->chores()->create(['name' => 'one']);
    Chore::create(['name' => 'of nobody']);

    expect($keeper->{$method}())->toBeTrue()
        ->and($keeper->exists)->toBeFalse()
        ->and(DB::table('owners')->count())->toBe(0)
        ->and(DB::table('items')->pluck('name')->all())->toBe(['of nobody']);
})->with(['delete', 'deleteQuietly']);

it('writes as Eloquent does in a transaction', function () {
    $seal = Seal::create(['name' => 'Founder']);
    $seal->color = 'red';

    expect($seal->save())->toBeTrue()
        ->and($seal->fresh()->color)->toBe('red');
});

it('does what a model does beside its write in the same transaction', function () {
    $postmark = Postmark::create(['name' => 'Founder', 'color' => 'red']);
    expect($postmark->fresh()->color)->toBe('black');

    Stamp::create(['name' => 'Founder']);
    Stamp::create(['name' => 'Other']);
    $postmark->delete();
    expect(Stamp::query()->pluck('name')->all())->toBe(['Other']);
});
