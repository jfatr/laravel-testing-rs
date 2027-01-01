<?php

use App\Enums\Plan;
use App\Enums\Seat;
use App\Exceptions\NotEnoughSeats;
use App\Models\Stamp;
use App\Models\Member;
use App\Models\Bundle;
use App\Models\Subscriber;
use App\Models\User;
use App\Models\Visit;
use Carbon\CarbonImmutable;
use Database\Factories\MemberFactory;
use Database\Factories\UserFactory;
use Illuminate\Contracts\Filesystem\FileNotFoundException;
use Illuminate\Database\Eloquent\Factories\Sequence;
use Illuminate\Support\Facades\File;
use Illuminate\Support\Facades\Hash;

function planOf(User $user): Plan
{
    $name = User::query()->whereKey($user->id)->value('name');

    return $name === 'Ada' ? Plan::Team : Plan::Free;
}

function plansByAddress(): array
{
    return Subscriber::query()->get()
        ->mapWithKeys(fn (Subscriber $member): array => [$member->email => ['text' => $member->name->value, 'plan' => $member->name]])
        ->sortKeys()->all();
}

it('goes through the create() of the factory', function () {
    $ada = User::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org']);
    $again = User::factory()->verified()->create(['name' => 'Ada Lovelace', 'email' => 'ada@example.org']);

    expect($again->getKey())->toBe($ada->getKey());
    $this->assertDatabaseCount('users', 1);
    $this->assertDatabaseHas('users', ['name' => 'Ada Lovelace', 'email_verified_at' => '2026-01-02 03:04:05']);

    User::factory()->create(['email' => 'grace@example.org']);
    User::factory()->count(2)->create();
    $this->assertDatabaseCount('users', 4);
});

it('gives a state the attributes before it', function () {
    $user = User::factory()->state(['name' => 'Ada'])->titled()->create();

    expect($user->name)->toBe('Dr. Ada')
        ->and(User::factory()->titled()->create()->name)->toStartWith('Dr. ');
});

it('gives a state what the test gave before it, in any way', function () {
    expect(User::factory(['name' => 'Ada'])->titled()->create()->name)->toBe('Dr. Ada')
        ->and(User::factory()->set('name', 'Ada')->titled()->create()->name)->toBe('Dr. Ada')
        ->and(User::factory()->state(['name' => 'Ada'])->titled()->titled()->create()->name)->toBe('Dr. Dr. Ada')
        ->and(User::factory()->state(['name' => 'Ada'])->titled()->make()->name)->toBe('Dr. Ada')
        ->and(User::factory()->state(['name' => 'Ada'])->titled()->raw()['name'])->toBe('Dr. Ada')
        // What create(), make() and raw() take is the last state.
        ->and(User::factory()->titled()->create(['name' => 'Ada'])->name)->toBe('Ada')
        ->and(User::factory()->titled()->make(['name' => 'Ada'])->name)->toBe('Ada')
        ->and(User::factory()->titled()->raw(['name' => 'Ada'])['name'])->toBe('Ada');

    $users = User::factory()->titled()->createMany([['name' => 'Ada'], ['email' => 'grace@example.org']]);
    expect($users[0]->name)->toBe('Ada')->and($users[1]->name)->toStartWith('Dr. ');
});

it('gives a state what the test gave, and not what the model makes of it', function () {
    $user = User::factory()->state(['password' => 'open sesame'])->hinted()->create();

    expect($user->remember_token)->toBe('like open sesame')
        ->and(Hash::check('open sesame', $user->password))->toBeTrue()
        ->and(User::factory()->state(['password' => 'open'])->hinted()->raw())->toMatchArray(['password' => 'open', 'remember_token' => 'like open']);

    $at = now()->addDay()->startOfDay();
    expect(User::factory()->state(['email_verified_at' => $at])->raw()['email_verified_at']->equalTo($at))->toBeTrue();
});

it('computes a column that the test gives as a function', function () {
    $slug = fn (array $attributes) => $attributes['name'].' at home';

    expect(User::factory()->create(['name' => 'Ada', 'remember_token' => $slug])->remember_token)->toBe('Ada at home')
        ->and(User::factory()->state(['remember_token' => $slug])->create(['name' => 'Ada'])->remember_token)->toBe('Ada at home')
        ->and(User::factory()->state(['remember_token' => $slug])->raw(['name' => 'Ada'])['remember_token'])->toBe('Ada at home')
        ->and(User::factory()->make(['name' => 'Ada', 'remember_token' => $slug])->remember_token)->toBe('Ada at home');
});

it('computes the columns in the order of the definition', function () {
    $row = User::factory()->raw(['password' => fn (array $attributes) => $attributes['name'].'!', 'name' => fn () => 'Ready']);

    expect([$row['name'], $row['password']])->toBe(['Ready', 'Ready!']);
});

it('goes on with a sequence, which knows the attributes', function () {
    $names = [['name' => 'Ada'], ['name' => 'Grace']];

    expect(User::factory()->count(3)->sequence(...$names)->titled()->create()->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace', 'Dr. Ada'])
        ->and(User::factory()->count(2)->state(new Sequence(...$names))->titled()->make()->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace'])
        ->and(array_column(User::factory()->count(2)->sequence(...$names)->titled()->raw(), 'name'))->toBe(['Dr. Ada', 'Dr. Grace'])
        ->and(User::factory()->forEachSequence(...$names)->titled()->create()->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace'])
        ->and(User::factory()->sequence(...$names)->titled()->createMany([[], []])->pluck('name')->all())->toBe(['Dr. Ada', 'Dr. Grace']);

    $numbered = User::factory()->count(2)->state(['name' => 'Ada'])
        ->sequence(fn (Sequence $sequence, array $attributes) => ['name' => $attributes['name'].' '.$sequence->index.' of '.$sequence->count]);
    expect($numbered->create()->pluck('name')->all())->toBe(['Ada 0 of 1', 'Ada 1 of 1'])
        ->and($numbered->create()->pluck('name')->all())->toBe(['Ada 2 of 1', 'Ada 3 of 1']);
});

it('gives the rows of a relation what the test gave to them, and the one that they are of', function () {
    $member = Member::factory()->state(['email' => 'ada@example.org'])
        ->has(Visit::factory()->count(2)->sequence(['user_agent' => 'one'], ['user_agent' => 'two'])->noted())
        ->create();
    expect($member->visits()->orderBy('payload')->pluck('payload')->all())->toBe(['with one', 'with two']);

    $member = Member::factory()->has(Visit::factory()->state(['user_agent' => 'phone'])->signed())->create(['email' => 'grace@example.org']);
    expect($member->visits()->value('payload'))->toBe('phone of grace@example.org')
        ->and(Visit::factory()->state(['user_agent' => 'phone'])->signed()->create()->payload)->toBe('phone of nobody');

    $members = Member::factory()->count(2)->has(Visit::factory()->sequence(['user_agent' => 'one'], ['user_agent' => 'two']))->create();
    expect($members->map(fn (Member $member) => $member->visits()->value('user_agent'))->all())->toBe(['one', 'two']);

    $visit = Visit::factory()->for($member)->numbered()->create();
    expect($visit->user_id)->toBe($member->id)->and($visit->last_activity)->toBe($member->id);
    $visit = Visit::factory()->state(['user_id' => $member])->numbered()->create();
    expect($visit->last_activity)->toBe($member->id);
});

it('makes no row for a parent that something else takes the place of', function () {
    $member = Member::factory()->create();
    Visit::factory()->state(['user_id' => Member::factory()])->create(['user_id' => $member->id]);
    Visit::factory()->state(['user_id' => Member::factory()])->state(fn (array $attributes) => ['user_id' => $member->id])->create();

    $this->assertDatabaseCount('users', 1);
});

it('does what afterMaking() says to what the test gave', function () {
    $factory = User::factory()->state(['name' => 'Ada'])->titled()->afterMaking(function (User $user): void {
        $user->name .= ' of London';
    });

    expect($factory->create()->name)->toBe('Dr. Ada of London')
        ->and($factory->make()->name)->toBe('Dr. Ada of London')
        ->and($factory->raw()['name'])->toBe('Dr. Ada')
        ->and($factory->create(['name' => 'Grace'])->fresh()->name)->toBe('Grace of London');
});

it('begins with what Pest.php does before each case', function () {
    expect($this->opened)->toBe(['Feature']);
});

it('asks a case of an enum with arguments', function () {
    expect(Plan::Team->allows('invite'))->toBe('invite.members.1')
        ->and(Plan::Team->allows('invite', seats: 3))->toBe('invite.members.3')
        ->and(Plan::Free->allows('invite'))->toBeNull()
        ->and(Plan::Team->called('Hello'))->toBe('Hello, Team')
        ->and(Seat::Team->allows('invite'))->toBe('a seat to invite')
        ->and(Seat::Team->module())->toBe('seats')
        ->and(Plan::withModule())->toContain(Plan::Team)->not->toContain(Plan::Free)
        ->and(Plan::cases())->toContain(Plan::Team, Plan::Free);

    $price = function (Plan $plan, string $name, ?Plan $before = null): string {
        if ($plan === Plan::Free) {
            $name = strtoupper($name);
        }

        return $name.($before === Plan::Team ? ' again' : '');
    };
    expect($price(Plan::Free, 'free'))->toBe('FREE')
        ->and($price(Plan::Team, 'team'))->toBe('team')
        ->and($price(Plan::Free, 'free', Plan::Team))->toBe('FREE again');

    User::factory()->create(['name' => 'free', 'email' => 'ada@example.org']);
    User::factory()->create(['name' => 'team', 'email' => 'grace@example.org']);
    expect(plansByAddress())->toBe([
        'ada@example.org' => ['text' => 'free', 'plan' => Plan::Free],
        'grace@example.org' => ['text' => 'team', 'plan' => Plan::Team],
    ]);
});

it('takes in a loop the enum that the file imports, and not another of its name', function () {
    $found = [];
    foreach ([1, 2] as $turn) {
        if ($turn === 2) {
            continue;
        }
        $found[] = Plan::Free->value;
        $found[] = Plan::Team->value;
        $found[] = Plan::Team->allows('invite');
    }

    expect($found)->toBe(['free', 'team', 'invite.members.1']);
});

it('reads a column through its accessor', function () {
    $member = Member::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org', 'password' => 'secret']);

    expect($member->name)->toBe('Ada <ada@example.org>')
        ->and($member->fresh()->name)->toBe('Ada <ada@example.org>')
        ->and($member->password)->toBe(Plan::Free)
        // A query for one column gives the accessor nothing else.
        ->and(Member::query()->pluck('name')->all())->toBe(['Ada'])
        ->and(Member::query()->value('name'))->toBe('Ada');
    $this->assertDatabaseHas('users', ['name' => 'Ada', 'password' => 'secret']);
});

it('takes for a column of an enum only its cases', function () {
    $member = Member::factory()->create();

    expect($member->remember_token)->toBe(Plan::Team)
        ->and(fn () => $member->update(['remember_token' => 'none']))->toThrow(ValueError::class);
    expect($member->fresh()->remember_token)->toBe(Plan::Team);
});

it('writes a model in its own way', function () {
    $member = Member::factory()->create(['email' => 'ada@example.org']);

    expect($member->update(['name' => 'Grace']))->toBeTrue()
        ->and(fn () => $member->fresh()->update(['email' => 'grace@example.org']))->toThrow(LogicException::class, 'An address stays as it is.');
    $this->assertDatabaseHas('users', ['name' => 'Grace', 'email' => 'ada@example.org']);
});

it('recycles a model as the parent of others', function () {
    $member = Member::factory()->create();
    $visits = Visit::factory()->count(2)->recycle($member)->create();

    expect($visits->pluck('user_id')->unique()->all())->toBe([$member->id]);
    $this->assertDatabaseCount('users', 1);
    // A new parent is as its factory configures it.
    expect(Visit::factory()->create()->member->remember_token)->toBe(Plan::Team);
    $this->assertDatabaseCount('users', 2);
});

it('writes rows that may be there already, and takes the columns of a factory', function () {
    $ada = User::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org']);
    $columns = User::factory()->titled()->raw(['email' => 'grace@example.org']);

    expect($columns['name'])->toStartWith('Dr. ')
        ->and($columns['email'])->toBe('grace@example.org')
        ->and($columns)->toBeArray()->not->toHaveKey('id')
        ->and(User::factory()->count(2)->raw())->toHaveCount(2);

    $written = User::query()->upsert([
        ['name' => 'Ada Lovelace', 'email' => 'ada@example.org', 'password' => 'new'],
        ['name' => 'Grace', 'email' => 'grace@example.org', 'password' => 'new'],
    ], ['email'], ['name']);

    expect($written)->toBe(2)
        ->and($ada->fresh()->name)->toBe('Ada Lovelace')
        ->and($ada->fresh()->password)->toBe($ada->password)
        ->and(User::query()->where('email', 'grace@example.org')->firstOr(fn () => 'nobody')->name)->toBe('Grace')
        ->and(User::query()->where('email', 'none@example.org')->firstOr(fn () => 'nobody'))->toBe('nobody');
    $this->assertDatabaseCount('users', 2);
});

it('makes a long sequence', function () {
    $rows = User::factory()->forEachSequence(...array_map(fn (int $number) => ['name' => "user $number"], range(1, 2000)))->raw();

    expect($rows)->toHaveCount(2000)
        ->and($rows[0]['name'])->toBe('user 1')
        ->and($rows[1999]['name'])->toBe('user 2000');
});

it('knows the name of a case that a variable has', function () {
    $plan = Plan::from('team');

    expect(strtolower($plan->name))->toBe('team');
});

it('knows the name of a case that a data set gives', function (Plan $plan, string $name) {
    expect(strtolower($plan->name))->toBe($name);
})->with([[Plan::Free, 'free'], [Plan::Team, 'team']]);

it('gives the case that a function says it gives', function () {
    $ada = User::factory()->create(['name' => 'Ada']);

    expect(planOf($ada))->toBe(Plan::Team)
        ->and(planOf(User::factory()->create(['name' => 'Grace'])))->toBe(Plan::Free);
});

it('compares each case of an enum with another', function () {
    foreach (Plan::cases() as $plan) {
        expect("{$plan->value}!")->toBe(match ($plan) {
            Plan::Free => 'free!',
            default => 'team!',
        })->and($plan === Plan::Team)->toBe($plan->value === 'team');
    }
});

it('makes the model of a class that a variable names', function () {
    foreach ([Member::class, User::class] as $model) {
        $made = $model::factory()->create(['name' => 'Ada']);

        expect($made)->toBeInstanceOf($model)
            ->and(['name' => $made->getRawOriginal('name'), 'plan' => Plan::from('team')->value])->toBe(['name' => 'Ada', 'plan' => 'team']);
    }
});

it('calls a static method of a factory', function () {
    $ada = User::factory()->create(['email' => UserFactory::addressOf('Ada')]);

    expect($ada->email)->toBe('ada@example.org')
        ->and(UserFactory::addressOf('Grace', domain: 'example.com'))->toBe('grace@example.com');
});

it('tells the day that a test writes from a date', function () {
    $written = User::factory()->verifiedOn('2026-11-16')->create();
    $made = User::factory()->verifiedOn(CarbonImmutable::parse('2026-11-16'))->create();

    expect($written->getRawOriginal('email_verified_at'))->toBe('2026-11-16 08:00:00')
        ->and($made->getRawOriginal('email_verified_at'))->toBe('2026-11-16 23:59:59');
});

it('throws what a method of the exception makes', function () {
    throw NotEnoughSeats::for('team', ['Grace', 'Ada']);
})->throws(NotEnoughSeats::class, 'The plan team has no seat for [Ada, Grace].');

it('reads the files of the application', function () {
    $written = File::get(database_path('factories/UserFactory.php'));

    expect($written)->toContain('function titled()')
        ->and(File::exists(base_path('routes/web.php')))->toBeTrue()
        ->and(File::exists(base_path('routes/none.php')))->toBeFalse()
        ->and(fn () => File::get(base_path('routes/none.php')))->toThrow(FileNotFoundException::class, 'File does not exist at path');
});

it('gives a column the default of its model before the one of its table', function () {
    $stamp = Stamp::create(['name' => 'Founder'])->refresh();

    expect($stamp->plan)->toBe('team')
        ->and($stamp->color)->toBe('blue');
});

it('calls a static method that a factory writes', function () {
    expect(MemberFactory::somebody('Ada'))->toBe(['name' => 'Mx Ada', 'email' => 'ada@example.com'])
        ->and(MemberFactory::somebody('Eva', of: 'lab'))->toBe(['name' => 'Mx Eva', 'email' => 'eva@lab.com'])
        ->and(MemberFactory::somebody(title: 'Dr', name: 'Bea')['name'])->toBe('Bea');
});

it('works out the columns in the order of the factory', function () {
    $bundle = Bundle::factory()->create();

    expect($bundle->name)->toBe('Second')
        ->and($bundle->log)->toBe('First 2.35')
        ->and($bundle->status)->toBe('ready')
        ->and($bundle->score)->toBe(7)
        ->and(Bundle::factory()->create()->fresh()->status)->toBe('ready');
});
