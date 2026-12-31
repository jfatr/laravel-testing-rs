<?php

use App\Models\Team;
use App\Models\User;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;

uses(RefreshDatabase::class);

function account(string $name): User
{
    return User::factory()->create(['name' => $name]);
}

function hear(int &$heard): void
{
    User::created(function () use (&$heard) {
        $heard++;
    });
}

function count_queries(int &$queries): void
{
    DB::listen(function () use (&$queries) {
        $queries++;
    });
}

function written(): int
{
    return Team::$written;
}

// How many teams began since the last time.
function begun(): int
{
    $begun = Team::$begun;
    Team::$begun = 0;

    return $begun;
}

function team(): Team
{
    return Team::factory()->create(['name' => $name ?? 'Nobody']);
}

it('sees the rows of the factory', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    $this->assertDatabaseHas('users', ['id' => $user->id, 'name' => 'Ada', 'email_verified_at' => null]);
    $this->assertDatabaseCount('users', 1);
    $this->assertModelExists($user);
    expect($user->wasRecentlyCreated)->toBeTrue()
        ->and($user->is(User::query()->sole()))->toBeTrue()
        ->and($user->created_at->lessThanOrEqualTo(now()))->toBeTrue()
        ->and(User::query()->where('name', 'Ada')->exists())->toBeTrue();
});

it('takes the rows away with the case', function () {
    $users = User::factory()->count(2)->create();

    expect($users)->toHaveCount(2)->and(User::count())->toBe(2);
});

it('makes the rows of a function of the file', function () {
    expect(account('Grace')->name)->toBe('Grace')->and(User::count())->toBe(1);
});

it('makes the rows of a larger expression', function () {
    $this->user = User::factory()->create(['name' => 'Joan']);

    expect($this->user->is(User::sole()))->toBeTrue()->and($this->user->remember_token)->toBe('completed');
});

it('takes from PHP what a state gives', function () {
    $user = User::factory()->verifiedOn(now()->setDate(2026, 3, 4))->create();

    expect($user->refresh()->email_verified_at->toDateTimeString())->toBe('2026-03-04 00:00:00');
});

it('stores a text of a fixed width and an instant in the zone of the application', function () {
    User::factory()->create(['code' => '0d754005', 'seen_at' => now()]);

    expect(User::where('code', '0d754005')->whereBetween('seen_at', [now()->subMinute(), now()->addMinute()])->exists())->toBeTrue();
});

it('has one password in PHP and in Rust', function () {
    $welcomed = User::factory()->welcomed()->create();

    expect($welcomed->password)->toBe(User::factory()->create()->password)
        ->and(cache("welcomed-{$welcomed->id}"))->toBeTrue()
        ->and(password_verify('secret', $welcomed->password))->toBeTrue();
});

it('hears the events of its rows', function () {
    $heard = 0;
    User::created(function () use (&$heard) {
        $heard++;
    });
    User::factory()->create();

    expect($heard)->toBe(1);
});

it('hears its rows from a function', function () {
    $heard = 0;
    hear($heard);
    User::factory()->create();

    expect($heard)->toBe(1);
});

it('begins each row once when Rust leaves the step', function () {
    begun();
    $team = Team::factory()->has(User::factory()->welcomed())->create(['name' => 'Blue']);

    expect(begun())->toBe(1)->and($team->slug)->toBe('blue')->and($team->users()->count())->toBe(1);
});

it('has the error of PHP for a row that is there already', function () {
    Team::factory()->create(['name' => 'Red']);
    begun();

    expect(fn () => Team::factory()->create(['name' => 'Red']))->toThrow(UniqueConstraintViolationException::class);
    expect(begun())->toBe(1);
});

it('tells the application of the rows that it writes', function () {
    Team::watch();
    Team::factory()->count(2)->create();

    expect(written())->toBe(2);
});

it('counts the queries of its rows', function () {
    $queries = 0;
    count_queries($queries);
    Team::factory()->create();

    expect($queries)->toBe(1);
});

it('runs a state with rows of its own once', function () {
    $team = Team::factory()->founded()->create();

    expect(User::count())->toBe(1)->and(User::sole()->team_id)->toBe($team->id);
});

it('leaves in each model what the test gave to it', function () {
    $users = User::factory()->createMany([['code' => '12345678'], ['name' => 'Edith']]);
    $at = now();
    $team = Team::factory()->create(['price' => 10, 'meta' => ['at' => $at]]);

    expect($users[0]->code)->toBe('12345678')
        ->and($team->price)->toBe(10)
        ->and($team->fresh()->price)->toBe('10.00')
        ->and($team->fresh()->meta)->toBe(['at' => $at->jsonSerialize()]);
});

it('asks for a variable that has no value yet', function () {
    expect(team()->name)->toBe('Nobody');
});

it('reads a condition after an orWhere() as SQL does', function () {
    account('Ada');
    account('Grace');
    User::factory()->create(['name' => 'Joan', 'code' => '12345678']);

    expect(User::query()->where('name', 'Ada')->orWhere('name', 'Joan')->where('code', 'other')->pluck('name')->all())->toBe(['Ada'])
        ->and(User::query()->where('name', 'Ada')->orWhere('name', 'Joan')->where('code', '12345678')->count())->toBe(2)
        ->and(User::query()->where('name', 'Ada')->where('code', 'other')->orWhere('name', 'Grace')->orWhere('name', 'Joan')->count())->toBe(2);
});

it('loads a relation once, and with what its function asks for', function () {
    $team = Team::factory()->create();
    User::factory()->create(['team_id' => $team->id, 'name' => 'Ada']);
    $before = $team->users->count();
    User::factory()->create(['team_id' => $team->id, 'name' => 'Grace']);

    expect($before)->toBe(1)
        ->and($team->users->count())->toBe(1)
        ->and($team->load(['users' => fn ($query) => $query->where('name', 'Grace')])->users->pluck('name')->all())->toBe(['Grace']);
});

it('reads a row again with its relations, and writes what the database works out', function () {
    $team = Team::factory()->create(['name' => 'Red', 'price' => 10]);
    User::factory()->create(['team_id' => $team->id, 'name' => 'Ada']);
    Team::query()->whereKey($team->id)->update(['price' => DB::raw('price * 2 + 1'), 'name' => 'Blue']);
    $again = $team->fresh(['users']);
    User::query()->where('team_id', $team->id)->delete();

    expect($again->price)->toBe('21.00')
        ->and($again->name)->toBe('Blue')
        ->and($again->users->pluck('name')->all())->toBe(['Ada'])
        ->and($team->relationLoaded('users'))->toBeFalse()
        ->and($team->fresh('users')->users)->toHaveCount(0);
});

it('asks a model for the rows of its table, for those beyond another one, and what it is', function () {
    $team = Team::factory()->create(['name' => 'Red']);
    $other = Team::factory()->create(['name' => 'Blue']);
    User::factory()->create(['team_id' => $other->id, 'name' => 'Ada']);
    User::factory()->create(['team_id' => $team->id, 'name' => 'Grace']);
    DB::statement('update teams set name = ? where id = ?', ['Green', $other->id]);

    expect($team->where('name', 'Green')->first()->id)->toBe($other->id)
        ->and($team->count())->toBe(2)
        ->and($other->ofAda->pluck('name')->all())->toBe(['Green'])
        ->and($team->ofAda)->toHaveCount(0)
        ->and($team instanceof Model)->toBeTrue()
        ->and($team instanceof Countable)->toBeFalse();
});

it('makes a model that is not saved, from its class and from a query', function () {
    $team = Team::make(['name' => 'Red']);
    $asked = Team::query()->make();

    expect($team)->toBeInstanceOf(Team::class)
        ->and($team->name)->toBe('Red')
        ->and($team->exists)->toBeFalse()
        ->and($asked->name)->toBeNull()
        ->and(Team::query()->count())->toBe(0);

    $team->setRelation('users', collect([User::make(['name' => 'Ada'])]));

    expect($team->users->first()->name)->toBe('Ada');
});
