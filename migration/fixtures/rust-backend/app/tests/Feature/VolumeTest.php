<?php

use App\Models\Series;
use App\Models\Volumes\Capable;
use App\Models\Volumes\Labelled;
use App\Models\Volumes\Numbered;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

it('makes rows whose observer asks a service for the next number', function () {
    Series::create(['name' => 'N', 'next' => 5]);
    Numbered::create(['name' => 'one', 'series' => 'N']);
    Numbered::create(['name' => 'two', 'series' => 'N']);
    Numbered::create(['name' => 'three']);

    expect(DB::table('volumes')->orderBy('id')->pluck('code', 'number')->all())->toBe([1 => 'V+N-0005', 2 => 'V+N-0006', 3 => 'no series for V']);
    expect(DB::table('volumes')->orderBy('id')->pluck('log')->all())->toBe(['one', 'two', 'three']);
    expect(DB::table('series')->orderBy('id')->pluck('next', 'name')->all())->toBe(['N' => 7, 'all' => 4]);
});

it('makes rows whose observer writes data objects', function () {
    Series::create(['name' => 'N']);
    $volume = Labelled::create(['name' => 'one']);

    $row = DB::table('volumes')->first();
    expect($row->code)->toBe('A-0003/one');
    expect($row->price)->toBe('3.50');
    expect($row->label)->toBe('{"code":{"series":"A","number":3,"suffix":null},"total":{"sum":3.5,"lines":2,"rest":{}},"array":{"series":"A","number":3,"suffix":null},"whole":2,"at":"2025-01-02T03:04:05.000000Z","series":{"name":"N"},"path":"a\\/b \\u00e9"}');
    $volume->update(['name' => 'other']);
    expect(DB::table('volumes')->value('label'))->toBe('{"series":"A","number":9,"suffix":null}');
});

it('makes rows whose observer asks what the model can do', function (?string $state, int $number) {
    Capable::create(['name' => 'one', 'state' => $state]);

    $row = DB::table('volumes')->first();
    expect($row->number)->toBe($number);
    expect($row->code)->toBe('!#ONE has labels');
    expect($row->log)->toBe('told');
})->with([['open', 1], [null, 0]]);
