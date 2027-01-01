<?php

use App\Models\Shelf;
use App\Observers\ShelfObserver;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

/** The place of each shelf, and those above each one from the nearest. */
function places(): array
{
    return DB::table('shelves')->orderBy('id')->pluck('position', 'name')->all();
}

function above(Shelf $shelf): array
{
    $names = DB::table('shelves')->pluck('name', 'id');

    return DB::table('shelves_closure')->where('descendant', $shelf->id)->orderBy('depth')->pluck('ancestor')->map(fn ($id) => $names[$id])->all();
}

it('gives a row of a tree its place and its ancestors', function () {
    $hall = Shelf::create(['name' => 'hall']);
    $attic = Shelf::create(['name' => 'attic']);
    $books = Shelf::create(['name' => 'books', 'parent_id' => $hall->id]);
    $maps = Shelf::create(['name' => 'maps', 'parent_id' => $books->id]);

    expect(places())->toBe(['hall' => 0, 'attic' => 1, 'books' => 0, 'maps' => 0])
        ->and($attic->position)->toBe(1)
        ->and(above($maps))->toBe(['maps', 'books', 'hall'])
        ->and(DB::table('shelves_closure')->count())->toBe(7);
});

it('makes room for a row of a tree that asks for a place', function () {
    foreach (['a', 'b', 'c', 'd'] as $name) {
        Shelf::create(['name' => $name]);
    }
    Shelf::create(['name' => 'far', 'position' => 40]);
    Shelf::create(['name' => 'first', 'position' => 0]);
    expect(places())->toBe(['a' => 1, 'b' => 2, 'c' => 3, 'd' => 5, 'far' => 4, 'first' => 0]);

    Shelf::query()->where('name', 'first')->firstOrFail()->update(['position' => 3]);
    expect(places())->toBe(['a' => 0, 'b' => 1, 'c' => 2, 'd' => 5, 'far' => 4, 'first' => 3]);
});

it('takes what is below a row of a tree with it', function () {
    $hall = Shelf::create(['name' => 'hall']);
    $attic = Shelf::create(['name' => 'attic']);
    $books = Shelf::create(['name' => 'books', 'parent_id' => $hall->id]);
    $maps = Shelf::create(['name' => 'maps', 'parent_id' => $books->id]);

    Shelf::query()->findOrFail($books->id)->update(['parent_id' => $attic->id]);
    expect(above($maps))->toBe(['maps', 'books', 'attic'])
        ->and(above($books))->toBe(['books', 'attic']);

    Shelf::query()->findOrFail($books->id)->update(['parent_id' => null]);
    expect(above($maps))->toBe(['maps', 'books'])
        ->and(above($books))->toBe(['books']);
});

it('asks for the rows that another query finds, and for those that it does not', function () {
    $hall = Shelf::create(['name' => 'hall']);
    Shelf::create(['name' => 'attic']);
    Shelf::create(['name' => 'books', 'parent_id' => $hall->id]);

    $below = DB::table('shelves_closure')->where('depth', '>', 0);
    $above = fn () => (clone $below)->whereColumn('ancestor', 'shelves.id');

    expect(Shelf::query()->whereExists($above())->pluck('name')->all())->toBe(['hall'])
        ->and(Shelf::query()->where('name', '!=', 'books')->whereNotExists($above())->where('position', 1)->pluck('name')->all())->toBe(['attic'])
        ->and(DB::table('shelves')->whereNotExists((clone $below)->whereColumn('shelves.id', '=', 'shelves_closure.descendant'))->orderBy('id')->pluck('name')->all())->toBe(['hall', 'attic'])
        // A name that both tables have is of the inner one.
        ->and(DB::table('shelves_closure')->whereExists(Shelf::query()->whereColumn('id', 'shelves_closure.ancestor')->where('name', 'hall'))->count())->toBe(2)
        ->and(Shelf::query()->whereNotExists(DB::table('shelves_closure')->where('depth', 9))->count())->toBe(3);
});

it('plucks a column of the tables that a query joins', function () {
    $hall = Shelf::create(['name' => 'hall']);
    $books = Shelf::create(['name' => 'books', 'parent_id' => $hall->id]);

    $joined = fn () => DB::table('shelves_closure')->join('shelves', 'shelves.id', '=', 'shelves_closure.ancestor')->orderBy('shelves_closure.depth');

    expect($joined()->where('descendant', $books->id)->pluck('shelves.name')->all())->toBe(['books', 'hall'])
        ->and($joined()->where('shelves_closure.descendant', $books->id)->pluck('depth', 'shelves.name')->all())->toBe(['books' => 0, 'hall' => 1])
        ->and($joined()->select('name')->where('depth', 1)->pluck('name')->all())->toBe(['hall'])
        ->and(Shelf::query()->join('shelves_closure', 'shelves.id', '=', 'shelves_closure.descendant')->where('depth', 1)->pluck('shelves.name')->all())->toBe(['books'])
        ->and(DB::table('public.shelves_closure')->join('public.shelves', 'public.shelves.id', '=', 'public.shelves_closure.ancestor')->where('public.shelves_closure.depth', 1)->pluck('public.shelves.name')->all())->toBe(['hall']);
});

it('keeps what the class of an observer remembers', function () {
    $hall = Shelf::create(['name' => 'hall.']);
    $attic = ShelfObserver::asWritten(fn () => Shelf::create(['name' => 'attic.']));
    $books = Shelf::create(['name' => 'books.']);

    expect([$hall->name, $attic->name, $books->name])->toBe(['hall', 'attic.', 'books'])
        ->and(DB::table('shelves')->orderBy('id')->pluck('name')->all())->toBe(['hall', 'attic.', 'books']);
});

it('counts with what a model keeps for its observer', function () {
    $first = Shelf::create(['name' => '#']);
    Shelf::create(['name' => 'attic']);
    $third = Shelf::create(['name' => '#']);

    // PHP keeps the count from one test to the next.
    expect($first->name)->toStartWith('shelf ')
        ->and((int) substr($third->name, 6) - (int) substr($first->name, 6))->toBe(2);
});

it('gives an observer the services that the container makes', function () {
    expect(Shelf::create(['name' => 'the shelf of @'])->name)->toBe('the shelf of nobody')
        ->and(Shelf::query()->value('name'))->toBe('the shelf of nobody');
});

/** Rows one after another, below this one or below none. */
function shelves(array $names, ?Shelf $parent = null): void
{
    foreach ($names as $name) {
        Shelf::create(['name' => $name, 'parent_id' => $parent?->id]);
    }
}

function shelf(string $name): Shelf
{
    return Shelf::query()->where('name', $name)->firstOrFail();
}

it('puts a row of a tree that is given no place after the others', function () {
    shelves(['a', 'b']);
    Shelf::create(['name' => 'c', 'position' => null]);
    expect(places())->toBe(['a' => 0, 'b' => 1, 'c' => 2]);

    shelf('b')->update(['position' => null]);
    expect(places())->toBe(['a' => 1, 'b' => 0, 'c' => 2]);
});

it('moves a row of a tree again in the same object', function () {
    shelves(['h', 'a', 'b', 'c', 'd']);
    $row = shelf('d');
    $row->update(['position' => 1]);
    $row->update(['parent_id' => shelf('h')->id]);

    expect(places())->toBe(['h' => 0, 'a' => 2, 'b' => 3, 'c' => 4, 'd' => 1]);
});

it('gives a row of a tree another place after another parent in the same object', function () {
    shelves(['h', 'a', 'b', 'c']);
    shelves(['x', 'y', 'z'], shelf('h'));
    $row = shelf('b');
    $row->update(['parent_id' => shelf('h')->id]);
    $row->update(['position' => 0]);

    expect(places())->toBe(['h' => 0, 'a' => 1, 'b' => 0, 'c' => 2, 'x' => 1, 'y' => 2, 'z' => 4]);
});

it('moves a row of a tree from the place that its object knows', function (bool $refreshes) {
    shelves(['h', 'a', 'b', 'c', 'd', 'e']);
    $row = shelf('c');
    shelf('a')->update(['position' => 4]);
    if ($refreshes) {
        $row->refresh();
    }
    expect($row->position)->toBe($refreshes ? 2 : 3);
    $row->update(['parent_id' => shelf('h')->id]);

    expect($row->position)->toBe($refreshes ? 2 : 3)
        ->and(places())->toBe(['h' => 0, 'a' => 3, 'b' => 1, 'c' => 2, 'd' => 3, 'e' => 4]);
})->with(['as it was read' => false, 'read again' => true]);

it('moves the object that created a row of a tree', function () {
    shelves(['h', 'a']);
    $row = Shelf::create(['name' => 'b']);
    shelves(['c', 'd']);
    $row->update(['parent_id' => shelf('h')->id]);
    expect(places())->toBe(['h' => 0, 'a' => 1, 'b' => 2, 'c' => 3, 'd' => 4]);

    $row->update(['parent_id' => null]);
    expect(places())->toBe(['h' => 0, 'a' => 1, 'b' => 2, 'c' => 4, 'd' => 5]);
});
