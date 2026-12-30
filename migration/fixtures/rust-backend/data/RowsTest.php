<?php

use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;

uses(RefreshDatabase::class);

function account(string $name): User
{
    return User::factory()->create(['name' => $name]);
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
