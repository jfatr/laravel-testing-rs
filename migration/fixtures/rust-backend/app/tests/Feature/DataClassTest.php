<?php

use App\Data\Place;
use App\Data\Spot;
use App\Models\Ribbon;
use App\Models\Owner;
use App\Models\Ticket;
use Illuminate\Support\Facades\DB;

it('makes data of a model with the method that takes it', function () {
    expect(Place::from(Owner::create(['name' => 'Ann']))->toArray())->toBe(['name' => 'Ann', 'floor' => 3]);
});

it('makes data of a text with the method that takes it', function () {
    $text = 'hall:2';

    expect(Place::from($text)->floor)->toBe(2)->and(Place::from('attic:5')->name)->toBe('attic');
});

it('makes data of an array as the package does when no method takes one', function () {
    expect(Place::from(['name' => 'x'])->toArray())->toBe(['name' => 'x', 'floor' => 0]);
});

it('makes data of the same data', function () {
    expect(Place::from(Place::from(['name' => 'x', 'floor' => 4]))->floor)->toBe(4);
});

it('calls the methods of a data class by their names', function () {
    expect(Place::fromMany('x', 2)->name)->toBe('X')->and(Place::fromText('u:1')->floor)->toBe(1);
});

it('makes data of an array with the method that takes it', function () {
    $row = ['title' => 'here', 'at' => 'hall:2'];
    $spot = Spot::from($row);

    expect($spot->name)->toBe('here')->and($spot->place->floor)->toBe(2)
        ->and(Spot::from(['title' => 't', 'at' => ['name' => 'n']])->toArray())->toBe(['name' => 't', 'place' => ['name' => 'n', 'floor' => 0]]);
});

it('makes data of a number with the method that takes it', function () {
    expect(Spot::from(3)->name)->toBe('spot 3');
});

it('reads a column without a value through a cast', function () {
    expect(Ticket::find(Ticket::create(['name' => 'one'])->id)->notes)->toBe([])->and((new Ticket)->notes)->toBe([]);
});

it('writes and reads a column through a cast', function () {
    $ticket = Ticket::create(['name' => 'one', 'notes' => ['longer' => 1, 'b' => 2]]);

    expect($ticket->notes)->toBe(['longer' => 1, 'b' => 2])->and($ticket->fresh()->notes)->toBe(['longer' => 1, 'b' => 2])
        ->and(DB::table('items')->value('notes'))->toBe('{"longer":1,"b":2}');
});

it('writes a collection through a cast', function () {
    expect(Ticket::create(['name' => 'one', 'notes' => collect(['k' => 1])])->fresh()->notes)->toBe(['k' => 1]);
});

it('writes through a cast that reads its model only when it reads', function () {
    Ribbon::create(['name' => 'one', 'notes' => ['a']]);

    expect(DB::table('items')->value('notes'))->toBe('["a"]');
});
