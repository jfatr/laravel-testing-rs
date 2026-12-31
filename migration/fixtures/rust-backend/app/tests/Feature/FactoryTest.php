<?php

use App\Enums\Plan;
use App\Enums\Seat;
use App\Models\User;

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

it('begins with what Pest.php does before each case', function () {
    expect($this->opened)->toBe(['Feature']);
});

it('asks a case of an enum with arguments', function () {
    expect(Plan::Team->allows('invite'))->toBe('invite.members.1')
        ->and(Plan::Team->allows('invite', seats: 3))->toBe('invite.members.3')
        ->and(Plan::Free->allows('invite'))->toBeNull()
        ->and(Plan::Team->called('Hello'))->toBe('Hello, Team')
        ->and(Seat::Team->allows('invite'))->toBe('a seat to invite')
        ->and(Seat::Team->module())->toBe('seats');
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

it('knows the name of a case that a variable has', function () {
    $plan = Plan::from('team');

    expect(strtolower($plan->name))->toBe('team');
});

it('knows the name of a case that a data set gives', function (Plan $plan, string $name) {
    expect(strtolower($plan->name))->toBe($name);
})->with([[Plan::Free, 'free'], [Plan::Team, 'team']]);
