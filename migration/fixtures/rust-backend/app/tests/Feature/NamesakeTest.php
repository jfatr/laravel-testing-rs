<?php

use App\Models\Item;
use App\Models\Owner;
use App\Observers\ItemObserver;
use App\Observers\OwnerObserver;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

// Two tables whose columns have the same names, and two observers of one short name.
uses(RefreshDatabase::class);

beforeEach(function () {
    $this->ann = Owner::create(['name' => 'ann', 'status' => 'good', 'score' => 3, 'notes' => ['kind' => 'x'], 'created_at' => '2026-01-01 10:00:00']);
    $this->bob = Owner::create(['name' => 'bob', 'status' => null, 'score' => 1, 'notes' => ['kind' => 'y'], 'created_at' => '2026-01-02 10:00:00']);
    $this->one = Item::create(['name' => 'one', 'owner_id' => $this->ann->id, 'status' => 'bad', 'score' => 1, 'notes' => ['kind' => 'y'], 'made_on' => '2026-02-01', 'sold_at' => '2026-02-03 10:00:00+00']);
    $this->two = Item::create(['name' => 'two', 'owner_id' => $this->bob->id, 'status' => 'good', 'score' => 3, 'notes' => ['kind' => 'x'], 'made_on' => '2026-02-02']);
    // The keys of both tables are apart.
    $this->none = Item::create(['name' => 'three', 'owner_id' => null]);
});

/** The names of the owners with an item for which the function's conditions hold. */
function ownersWith(Closure $conditions): array
{
    $items = $conditions(DB::table('items')->whereColumn('items.owner_id', 'owners.id'));

    return Owner::query()->whereExists($items)->orderBy('id')->pluck('name')->all();
}

/** The number that the observer of one class wrote. */
function seenOf(string $log): int
{
    preg_match('/seen (\d+);/', $log, $found);

    return (int) $found[1];
}

/** The number that the parent of both wrote. */
function allOf(string $log): int
{
    preg_match('/all (\d+);/', $log, $found);

    return (int) $found[1];
}

/** What each child says that they counted. */
function countedByBoth(): array
{
    return [OwnerObserver::$all, ItemObserver::$all];
}

function countFrom(int $all): void
{
    OwnerObserver::$all = $all;
}

it('compares a column of the query around with a value', function () {
    expect(ownersWith(fn ($items) => $items->where('owners.status', 'good')))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->where('items.status', 'good')))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->where('status', 'good')))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->whereNull('owners.status')))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->whereNotNull('owners.status')))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->whereIn('owners.status', ['good'])))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->whereNotIn('owners.name', ['ann'])))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->where('owners.name', 'like', 'an%')))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->whereBetween('owners.score', [2, 4])))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->where('owners.score', '>', DB::raw('items.score'))))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->where('items.score', '>', DB::raw('owners.score'))))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->where(fn ($either) => $either->where('owners.name', 'ann')->orWhere('items.name', 'nothing'))))->toBe(['ann']);
});

it('asks for the JSON and the dates of the query around', function () {
    expect(ownersWith(fn ($items) => $items->where('owners.notes->kind', 'x')))->toBe(['ann'])
        ->and(ownersWith(fn ($items) => $items->where('items.notes->kind', 'x')))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->whereDate('owners.created_at', '2026-01-02')))->toBe(['bob'])
        ->and(ownersWith(fn ($items) => $items->whereDate('items.made_on', '2026-02-01')))->toBe(['ann']);
});

it('has the nearest query around for a table of two', function () {
    $owners = DB::table('owners')->whereColumn('owners.id', 'items.owner_id')->where('owners.name', 'bob');
    expect(ownersWith(fn ($items) => $items->whereExists($owners)))->toBe(['bob']);

    $same = DB::table('owners')->where('owners.name', 'bob');
    expect(Owner::query()->whereExists($same)->orderBy('id')->pluck('name')->all())->toBe(['ann', 'bob'])
        ->and(DB::table('items')->whereNotExists(DB::table('owners')->whereColumn('owners.id', 'items.owner_id')->where('items.status', 'bad'))->orderBy('id')->pluck('name')->all())->toBe(['two', 'three']);
});

it('reads one of two columns of a name over a join', function () {
    $joined = fn () => DB::table('items')->join('owners', 'owners.id', '=', 'items.owner_id');

    expect($joined()->where('owners.status', 'good')->pluck('items.id')->all())->toBe([$this->one->id])
        ->and($joined()->where('items.status', 'good')->pluck('items.name')->all())->toBe(['two'])
        ->and($joined()->where('items.status', 'good')->pluck('owners.name')->all())->toBe(['bob'])
        ->and($joined()->orderBy('items.id')->pluck('items.name')->all())->toBe(['one', 'two'])
        ->and($joined()->orderByDesc('owners.id')->pluck('items.name')->all())->toBe(['two', 'one'])
        ->and($joined()->orderBy('items.score')->pluck('owners.name', 'items.owner_id')->all())->toBe([$this->ann->id => 'ann', $this->bob->id => 'bob'])
        ->and($joined()->orderBy('items.id')->select('items.name', 'owners.status')->get()->map(fn ($row) => [$row->name, $row->status])->all())->toBe([['one', 'good'], ['two', null]])
        ->and($joined()->where('items.score', 1)->select('items.name', 'owners.name')->first()->name)->toBe('ann')
        ->and($joined()->where('items.score', '<', DB::raw('owners.score'))->pluck('items.name')->all())->toBe(['one']);
});

it('reads its own column over a join as its model does', function () {
    $joined = fn () => Item::query()->join('owners', 'owners.id', '=', 'items.owner_id')->where('owners.status', 'good');

    expect($joined()->pluck('items.name')->all())->toBe(['ONE'])
        ->and($joined()->pluck('owners.name')->all())->toBe(['ann'])
        ->and($joined()->pluck('made_on')->first()->toDateString())->toBe('2026-02-01');
});

it('leaves a text that is written as a date', function () {
    $this->ann->update(['name' => '2026-01-15T18:45:00Z']);
    $joined = DB::table('items')->join('owners', 'owners.id', '=', 'items.owner_id')->where('items.score', 1);

    expect((clone $joined)->pluck('owners.name')->all())->toBe(['2026-01-15T18:45:00Z'])
        ->and((clone $joined)->pluck('owners.created_at')->all())->toBe(['2026-01-01 10:00:00'])
        ->and((clone $joined)->pluck('items.sold_at')->all())->toBe([DB::table('items')->where('score', 1)->value('sold_at')]);

    $row = Owner::query()->selectRaw("name, created_at as since, 'at 2026' as said")->orderBy('id')->toBase()->first();
    expect($row->name)->toBe('2026-01-15T18:45:00Z')
        ->and($row->since)->toBe('2026-01-01 10:00:00')
        ->and($row->said)->toBe('at 2026');
});

it('groups the rows of a query', function () {
    $four = Item::create(['name' => 'four', 'status' => 'good', 'score' => 2]);
    $groups = Item::query()->selectRaw('status, count(*) as entries, sum(score) as points, sum(id::bigint) as keys')->whereNotNull('status')->groupBy('status')->orderBy('status');

    // PostgreSQL adds its `bigint` up as a decimal number, which PHP has as text.
    $keys = (string) ($this->two->id + $four->id);
    expect($groups->get()->toArray())->toBe([
        ['status' => 'bad', 'entries' => 1, 'points' => 1, 'keys' => (string) $this->one->id],
        ['status' => 'good', 'entries' => 2, 'points' => 5, 'keys' => $keys],
    ])
        ->and(DB::table('items')->select('status')->groupBy('status', 'score')->orderBy('score')->whereNotNull('status')->get()->pluck('status')->all())->toBe(['bad', 'good', 'good']);
});

it('counts apart in two observers of one short name', function () {
    $first = Owner::create(['name' => 'x']);
    Item::create(['name' => 'y']);

    expect(seenOf(Owner::create(['name' => 'z'])->log) - seenOf($first->log))->toBe(1);
});

it('counts in the one place of a parent for its children', function () {
    $first = Owner::create(['name' => 'x']);
    $second = Item::create(['name' => 'y']);
    expect(allOf($second->log) - allOf($first->log))->toBe(1)
        ->and(countedByBoth())->toBe([allOf($second->log), allOf($second->log)]);

    countFrom(40);
    expect(Item::create(['name' => 'z'])->log)->toContain('all 41;');
});
