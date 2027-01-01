<?php

use App\Models\Badge;
use App\Models\Team;
use App\Models\User;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\UniqueConstraintViolationException;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Hash;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Str;
use Tests\Elsewhere;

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

it('gives a state what the test gave before it', function () {
    $names = [['name' => 'Ada'], ['name' => 'Grace']];

    expect(User::factory()->state(['name' => 'Ada'])->titled()->create()->name)->toBe('Dr. Ada')
        ->and(User::factory(['name' => 'Ada'])->titled()->create()->name)->toBe('Dr. Ada')
        ->and(User::factory()->state(['name' => 'Ada'])->titled()->titled()->create()->name)->toBe('Dr. Dr. Ada')
        ->and(User::factory()->titled()->create(['name' => 'Ada'])->name)->toBe('Ada')
        ->and(User::factory()->titled()->create()->name)->toStartWith('Dr. ')
        ->and(User::factory()->count(3)->sequence(...$names)->titled()->create()->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace', 'Dr. Ada'])
        ->and(User::factory()->titled()->createMany($names)->pluck('name')->all())->toBe(['Ada', 'Grace'])
        ->and(User::factory()->sequence(...$names)->titled()->createMany([[], []])->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace']);

    $team = Team::factory()->has(User::factory()->count(2)->sequence(...$names)->titled())->create();
    expect($team->users()->orderBy('id')->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace']);

    $teams = Team::factory()->count(2)->has(User::factory()->sequence(...$names))->create();
    expect($teams->map(fn (Team $team) => $team->users()->sole()->name)->all())->toBe(['Ada', 'Grace']);
});

it('gives a state what the test gave, and not what the model makes of it', function () {
    $user = User::factory()->state(['password' => 'sesame-1'])->hinted()->create();

    expect($user->code)->toBe('sesame-1')->and(Hash::check('sesame-1', $user->password))->toBeTrue();
});

it('gives a state the parent of its row', function () {
    $team = Team::factory()->create();
    $badge = Badge::factory()->for($team)->repeated()->create();
    expect($badge->team_id)->toBe($team->id)->and($badge->first_team_id)->toBe($team->id);

    $badge = Badge::factory()->state(['team_id' => $team->id])->repeated()->create();
    expect($badge->first_team_id)->toBe($team->id)->and(Team::count())->toBe(1);

    // The row has a date in another way than the test writes it, so PHP makes the second one.
    expect(Badge::factory()->state(['given_at' => null])->counted()->create()->counted_from)->toBeNull()
        ->and(Badge::factory()->state(['given_at' => '2026-01-02 03:04:05'])->counted()->create()->counted_from)->toBe('2026-01-02 03:04:05');

    $badge = Badge::factory()->state(['price' => 10, 'given_at' => '2026-01-02 03:04:05'])->dearer()->create();
    expect($badge->label)->toBe('10 at 2026-01-02 03:04:05')->and($badge->fresh()->price)->toBe('30.00');
});

it('stores a text of a fixed width and an instant in the zone of the application', function () {
    User::factory()->create(['code' => '0d754005', 'seen_at' => now()]);

    expect(User::where('code', '0d754005')->whereBetween('seen_at', [now()->subMinute(), now()->addMinute()])->exists())->toBeTrue();
});

it('counts the days between two dates when the clocks change', function () {
    foreach (['a' => '2026-01-01', 'b' => '2026-06-30', 'c' => '2026-10-24 12:00:00', 'd' => '2026-10-25 08:00:00', 'e' => '2026-10-26 11:00:00'] as $name => $seen) {
        $at[$name] = User::factory()->create(['created_at' => $seen])->fresh()->created_at;
    }

    expect($at['a']->diffInDays($at['b']))->toBe(180.0)
        ->and($at['b']->diffInDays($at['a']))->toBe(-180.0)
        ->and($at['b']->diffInDays($at['a'], true))->toBe(180.0)
        ->and($at['a']->diffInWeeks($at['b']))->toBe(180 / 7)
        ->and($at['c']->diffInDays($at['d']))->toBe(0.84)
        ->and($at['c']->diffInDays($at['e']))->toBe(47 / 24);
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
    User::factory()->create(['team_id' => $team->id, 'name' => 'Grace', 'code' => '7']);
    DB::statement('update teams set name = ? where id = ?', ['Green', $other->id]);

    expect($team->where('name', 'Green')->first()->id)->toBe($other->id)
        ->and($team->count())->toBe(2)
        ->and($other->ofAda->pluck('name')->all())->toBe(['Green'])
        ->and($team->ofAda)->toHaveCount(0)
        ->and($team->ofSeven->pluck('name')->all())->toBe(['Red'])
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

it('makes rows for an owner of any class', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    $given = Team::factory()->for($user, 'owner')->create();
    $made = Team::factory()->for(User::factory()->state(['name' => 'Grace']), 'owner')->count(2)->create();

    expect($given->owner_type)->toBe(User::class)
        ->and($given->owner_id)->toBe($user->id)
        ->and($made->first()->owner->name)->toBe('Grace')
        ->and($made->pluck('owner_id')->unique())->toHaveCount(1);
});

it('adds an entry to a ZIP file that is there, and forgets a disk', function () {
    $path = sys_get_temp_dir().'/rows-'.Str::random(12).'.zip';
    $zip = new ZipArchive;
    $zip->open($path, ZipArchive::CREATE);
    $zip->addFromString('a.txt', 'one');
    $zip->addFromString('b.txt', 'two two two');
    $zip->close();
    $zip->open($path);
    $zip->addFromString('a.txt', (string) preg_replace('/two/', '[$0]', 'two two two', 2));
    $zip->addFromString('c.txt', 'three');
    $files = $zip->numFiles;
    $zip->close();
    $zip->open($path);
    $read = [$zip->getFromName('a.txt'), $zip->getFromName('b.txt'), $zip->getFromName('c.txt'), $zip->getFromName('d.txt')];
    $zip->close();
    unlink($path);
    Storage::forgetDisk('local');

    expect($read)->toBe(['[two] [two] two', 'two two two', 'three', false])
        ->and($files)->toBe(3)
        ->and($zip->numFiles)->toBe(0);
});

it('finds rows by what the JSON of a column has', function () {
    $tried = fn (array $meta) => Team::factory()->create(['meta' => $meta])->id;
    [$none, $two] = [$tried(['tries' => [], 'sent' => ['at' => '2026-03-04 10:00:00']]), $tried(['tries' => ['a', 'b'], 'sent' => ['at' => '2026-05-06 10:00:00']])];

    expect(Team::query()->whereJsonLength('meta->tries', 0)->pluck('id')->all())->toBe([$none])
        ->and(Team::query()->whereJsonLength('meta->tries', '>=', 1)->pluck('id')->all())->toBe([$two])
        ->and(Team::query()->whereDate('meta->sent->at', '<=', '2026-03-04')->pluck('id')->all())->toBe([$none])
        ->and(Team::query()->whereJsonLength('meta->tries', 5)->orWhereJsonLength('meta->tries', 2)->pluck('id')->all())->toBe([$two]);
});

it('reaches the rows behind another table by a method that is told its class', function () {
    $team = Team::factory()->create(['name' => 'Red']);
    $ada = User::factory()->create(['email' => 'ada@example.org']);
    $grace = User::factory()->create(['email' => 'grace@example.org']);
    foreach ([$ada, $grace] as $user) {
        $user->forceFill(['team_id' => $team->id])->save();
        Team::factory()->create(['name' => "Of {$user->id}", 'price' => '12.50', 'owner_id' => $user->id, 'owner_type' => User::class]);
    }
    $found = $team->teamsThrough(User::class, 'ada@example.org')->get();

    expect($found->pluck('name')->all())->toBe(["Of {$ada->id}"])->and($found->first()->price)->toBe('12.50')
        ->and($team->ofUsers->pluck('name')->sort()->values()->all())->toBe(["Of {$ada->id}", "Of {$grace->id}"])
        ->and($team->ofUsers()->where('email', 'grace@example.org')->count())->toBe(1);
});

it('knows which casts of a model are classes', function () {
    expect(Team::factory()->create()->castClasses())->toBe(['created_at' => true, 'opens_at' => false]);
});

it('finds the rows whose keys are in the JSON of a column', function () {
    [$ada, $grace, $joan] = [User::factory()->create(), User::factory()->create(), User::factory()->create()];
    $team = Team::factory()->create(['meta' => ['guests' => [$ada->id, $joan->id], 'host' => $grace->id]]);

    expect($team->guests->pluck('id')->sort()->values()->all())->toBe([$ada->id, $joan->id])
        ->and($team->host->pluck('id')->all())->toBe([$grace->id])
        ->and($team->guests()->count())->toBe(2)
        ->and(Team::factory()->create(['meta' => []])->guests)->toBeEmpty();
});

it('finds the one of many that a relation is of', function () {
    $team = Team::factory()->create();
    $users = collect(['b', 'c', 'a'])->map(function (string $code) use ($team) {
        $user = User::factory()->create();
        $user->forceFill(['team_id' => $team->id, 'code' => $code])->save();

        return $user->id;
    });

    expect($team->lastByCode->id)->toBe($users[1])
        ->and($team->newestUser->id)->toBe($users[2])
        ->and($team->newestUser()->where('code', 'b')->exists())->toBeFalse()
        ->and(Team::factory()->create()->newestUser)->toBeNull();
});

it('knows the date that a cast of the application gives', function () {
    $team = Team::factory()->create(['opens_at' => '2026-03-04 10:00:00']);

    expect($team->opensOnADate())->toBeTrue()
        ->and($team->datesAmong('opens_at', 'created_at'))->toBe(['opens_at' => true, 'created_at' => true])
        ->and(Team::factory()->create()->opensOnADate())->toBeFalse();
});

it('asks another connection for the rows of a model that is there', function () {
    config(['database.connections.second' => config('database.connections.pgsql')]);
    account('Ada');

    $this->assertDatabaseCount(Elsewhere::class, 0);
    $this->assertDatabaseCount((new User)->setConnection('second'), 0);
    $this->assertDatabaseCount(User::class, 1);
    DB::purge('second');
});

it('asks for the rows of a table with a prefix', function () {
    account('Ada');
    DB::statement('create table app_users (id bigint)');
    DB::connection()->setTablePrefix('app_');
    $this->assertDatabaseCount('users', 0);
    DB::connection()->setTablePrefix('');

    $this->assertDatabaseCount('users', 1);
});

it('leaves a row that an event refuses, and a column that one takes away', function () {
    $refused = Team::factory()->create(['name' => 'Refused']);
    $unpriced = Team::factory()->create(['name' => 'Unpriced', 'price' => 10]);

    expect($refused->exists)->toBeFalse()
        ->and(Team::query()->pluck('name')->all())->toBe(['Unpriced'])
        ->and($unpriced->fresh()->price)->toBeNull();
});

it('makes once what the test gives to a factory that it kept', function () {
    $factory = Badge::factory()->state(['given_at' => '2026-01-02 03:04:05'])->counted();
    $badge = $factory->create(['team_id' => Team::factory()->create()->id]);

    expect($badge->counted_from)->toBe('2026-01-02 03:04:05')
        ->and(Team::count())->toBe(1);
});

it('gives back the numbers of the rows that it tried first', function () {
    DB::statement('alter sequence teams_id_seq restart with 1000');
    $next = DB::selectOne('select last_value + is_called::int as next from badges_id_seq')->next;
    $badge = Badge::factory()->for(Team::factory()->state(['name' => 'Tried']))->create(['label' => 'tried']);

    expect([$badge->team_id, $badge->id])->toBe([1000, $next]);
});

it('changes how its connection gives a row', function () {
    $pdo = DB::connection()->getPdo();
    $pdo->setAttribute(PDO::ATTR_STRINGIFY_FETCHES, true);
    $pdo->setAttribute(PDO::ATTR_CASE, PDO::CASE_UPPER);

    expect(DB::selectOne('select 7 as seven')->SEVEN)->toBe('7');
});

it('has a connection as new after the case before it', function () {
    expect(DB::selectOne('select 7 as seven')->seven)->toBe(7);
});
