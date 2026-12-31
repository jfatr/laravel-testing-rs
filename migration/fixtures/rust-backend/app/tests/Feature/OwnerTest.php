<?php

use App\Models\Notice;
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
