<?php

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
