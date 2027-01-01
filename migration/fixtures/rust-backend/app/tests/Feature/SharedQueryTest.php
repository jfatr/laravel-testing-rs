<?php

use App\Models\Item;
use App\Models\Owner;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

// A query is one object for all who have it: what one of them asks for, the others have too.
uses(RefreshDatabase::class);

beforeEach(function () {
    foreach (['one' => 1, 'two' => 2, 'three' => 3, 'four' => 4] as $name => $score) {
        Owner::create(['name' => $name, 'score' => $score]);
    }
});

function scoredOver($query, int $score): void
{
    $query->where('score', '>', $score);
}

function scoredUnder($query, int $score)
{
    return $query->where('score', '<', $score);
}

function namesOf($query): array
{
    return $query->orderBy('score')->pluck('name')->all();
}

it('keeps what a function of the test asks a query for', function (string $kind) {
    $query = match ($kind) {
        'rows' => DB::table('owners'),
        'models' => Owner::query(),
        'models with a condition' => Owner::where('score', '>', 0),
    };
    scoredOver($query, 1);
    expect($query->count())->toBe(3);

    // What it gives is the same query, whoever reads it.
    scoredUnder($query, 4);
    expect($query->count())->toBe(2)->and(namesOf($query))->toBe(['two', 'three']);

    $narrow = function ($owners) {
        scoredOver($owners, 2);
    };
    $narrow($query);
    expect($query->pluck('name')->all())->toBe(['three']);
})->with(['rows', 'models', 'models with a condition']);

it('has one query in two variables', function () {
    $query = Owner::query();
    $same = $query;
    $over = $query->where('score', '>', 1);
    expect([$query->count(), $same->count(), $over->count()])->toBe([3, 3, 3]);

    $over->where('score', '<', 4);
    expect([$query->count(), $same->count(), $over->count()])->toBe([2, 2, 2]);

    $same->where('name', 'two');
    expect([$query->count(), $same->count(), $over->count()])->toBe([1, 1, 1])
        ->and($over)->toBe($query);
});

it('has one query in a list, in a property and in a closure', function () {
    $query = DB::table('owners');
    $kept = ['owners' => $query];
    $this->owners = $query;
    $narrow = fn () => $query->where('score', '>', 1);
    $narrow();
    expect([$query->count(), $kept['owners']->count(), $this->owners->count()])->toBe([3, 3, 3]);

    $kept['owners']->where('score', '>', 2);
    expect([$query->count(), $kept['owners']->count(), $this->owners->count()])->toBe([2, 2, 2]);

    $this->owners->where('score', '>', 3);
    expect([$query->count(), $kept['owners']->count(), $this->owners->count()])->toBe([1, 1, 1]);
});

it('goes on with a query that was read in the middle', function () {
    $query = Owner::query();
    $some = $query->where('score', '>', 1)->count();
    expect($some)->toBe(3)->and($query->count())->toBe(3);

    expect($query->where('score', '<', 4)->exists())->toBeTrue()
        ->and($query->count())->toBe(2)
        ->and($query->where('name', 'two')->pluck('name')->all())->toBe(['two'])
        ->and($query->get())->toHaveCount(1);
});

it('leaves a copy apart', function () {
    $query = Owner::where('score', '>', 1);
    $copy = clone $query;
    $other = $query->clone();
    $copy->where('name', 'two');
    $other->where('name', 'nothing');
    expect([$query->count(), $copy->count(), $other->count()])->toBe([3, 1, 0]);

    $query->where('score', '>', 3);
    expect([$query->count(), $copy->count(), $other->count()])->toBe([1, 1, 0])
        ->and((clone $query)->where('name', 'nothing')->count())->toBe(0)
        ->and($query->count())->toBe(1)
        ->and($copy)->not->toBe($query);
});

it('leaves in a query the limit of what reads one row', function () {
    $read = function (Closure $read): array {
        $query = Owner::query()->orderBy('score');
        $read($query);

        return $query->pluck('name')->all();
    };
    $two = Owner::firstWhere('name', 'two');
    expect($read(fn ($query) => $query->first()))->toBe(['one'])
        ->and($read(fn ($query) => $query->value('name')))->toBe(['one'])
        ->and($read(fn ($query) => $query->find($two->id)))->toBe(['two'])
        ->and($read(fn ($query) => $query->find([$two->id])))->toBe(['two'])
        ->and($read(fn ($query) => $query->firstWhere('name', 'three')))->toBe(['three'])
        ->and($read(fn ($query) => $query->firstOrNew(['name' => 'four'])))->toBe(['four'])
        ->and($read(fn ($query) => $query->firstOrCreate(['name' => 'four'])))->toBe(['one', 'two', 'three', 'four'])
        ->and($read(fn ($query) => $query->max('score')))->toBe(['one', 'two', 'three', 'four'])
        ->and($read(fn ($query) => $query->get()))->toBe(['one', 'two', 'three', 'four']);

    $query = DB::table('owners')->orderBy('score');
    $query->first();
    expect($query->get())->toHaveCount(1)->and($query->pluck('name')->all())->toBe(['one']);
});

it('counts all the rows of a query with a limit', function () {
    expect(DB::table('owners')->limit(2)->count())->toBe(4)
        ->and(Owner::limit(2)->count())->toBe(4)
        ->and(Owner::limit(2)->get())->toHaveCount(2);
});

it('gives a function the query itself', function () {
    $query = Owner::query();
    $query->when(true, function ($owners) {
        $owners->where('score', '>', 1);
    });
    expect($query->count())->toBe(3);

    $query->tap(function ($owners) {
        $owners->where('score', '>', 2);
    });
    expect($query->count())->toBe(2);

    // where() doesn't read what its function gives.
    $query->where(fn ($owners) => (clone $owners)->where('name', 'nothing'));
    expect($query->count())->toBe(2);
    $query->where(function ($owners) {
        $owners->where('name', 'four')->orWhere('name', 'one');
    });
    expect($query->pluck('name')->all())->toBe(['four']);
});

it('has the same query without its models', function () {
    $query = Owner::query();
    $rows = $query->toBase();
    $rows->where('score', '>', 1);
    expect([$query->count(), $rows->count()])->toBe([3, 3]);

    $query->where('score', '>', 2);
    expect([$query->count(), $rows->count()])->toBe([2, 2])
        ->and($query->first()->name)->toBe('three')
        ->and($rows->pluck('name')->all())->toBe(['three']);
});

it('has a copy without its models when the model has scopes', function () {
    Item::create(['name' => 'one', 'score' => 1]);
    Item::create(['name' => 'two', 'score' => 2]);
    $query = Item::query();
    $rows = $query->toBase();
    $rows->where('score', 1);
    expect([$query->count(), $rows->count()])->toBe([2, 1]);

    $all = Item::withTrashed();
    $all->toBase()->where('score', 1);
    expect($all->count())->toBe(1);
});
