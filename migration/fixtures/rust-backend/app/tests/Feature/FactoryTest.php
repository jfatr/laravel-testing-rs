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
        ->and(Seat::Team->allows('invite'))->toBe('a seat to invite');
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
