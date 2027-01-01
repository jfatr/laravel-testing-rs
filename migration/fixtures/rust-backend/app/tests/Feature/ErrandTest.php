<?php

use App\Enums\Mood;
use App\Models\Errand;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

function keptLog(Errand $errand): ?string
{
    return DB::table('items')->where('id', $errand->id)->value('log');
}

it('gives the service of an observer the case that a column has', function () {
    $errand = Errand::create(['name' => 'post']);
    expect(keptLog($errand))->toBe('nothing > the mood good, good');

    $errand->update(['status' => Mood::Bad]);
    expect(keptLog($errand))->toBe('the mood good > the mood bad, bad');
});

it('reads the cases that a constant of the model has', function () {
    expect(keptLog(Errand::create(['name' => 'LATE', 'status' => null])))->toBe('nothing > no mood, bad')
        ->and(keptLog(Errand::create(['name' => 'whenever', 'status' => null])))->toBe('nothing > no mood, none')
        ->and(Errand::MOODS['soon'])->toBe(Mood::Good)
        ->and(Errand::MOODS['soon'])->not->toBe('good')
        ->and(Errand::MOODS)->toBe(['late' => Mood::Bad, 'soon' => Mood::Good])
        ->and(array_keys(Errand::MOODS))->toBe(['late', 'soon']);
});

it('reads a query without what it would load', function () {
    Errand::create(['name' => 'post']);

    expect(Errand::query()->without('owner')->where('name', 'post')->count())->toBe(1)
        ->and(Errand::query()->without(['owner', 'letters'])->firstOrFail()->name)->toBe('post');
});

it('tells an observer whether the row goes for good', function () {
    $kept = Errand::create(['name' => 'kept']);
    $gone = Errand::create(['name' => 'gone']);

    $gone->forceDelete();
    expect(DB::table('items')->count())->toBe(1)
        ->and(keptLog($kept))->toBe('the other one is gone')
        ->and($gone->isForceDeleting())->toBeFalse();

    $kept->delete();
    expect(keptLog($kept))->toBe('deleted')
        ->and($kept->trashed())->toBeTrue();
});
