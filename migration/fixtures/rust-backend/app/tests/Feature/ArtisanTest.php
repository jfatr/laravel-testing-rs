<?php

use App\Console\Commands\QuietlyRetitlesAccount;
use App\Console\Commands\RetitlesAccount;
use App\Models\User;
use App\Services\Renamer;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Artisan;

uses(RefreshDatabase::class);

it('answers for a command that a service runs', function () {
    Artisan::shouldReceive('call')->once()->with('accounts:rename', ['id' => 3, 'name' => 'Ada'])->andReturn(0);

    expect((new Renamer)->rename(3, 'Ada'))->toBeTrue();
});

it('answers in turn for the commands of a service', function () {
    Artisan::shouldReceive('call')->twice()->andReturn(1, 0);
    $renamer = new Renamer;

    expect([$renamer->rename(3, 'Ada'), $renamer->rename(4, 'Bob')])->toBe([false, true]);
});

it('throws for a command that a service runs', function () {
    Artisan::shouldReceive('call')->once()->andThrow(new RuntimeException('no command'));

    expect(fn () => (new Renamer)->rename(3, 'Ada'))->toThrow(RuntimeException::class, 'no command');
});

it('answers for a command that the test runs', function () {
    $ran = [];
    Artisan::shouldReceive('call')->andReturnUsing(function (string $command, array $given = []) use (&$ran): int {
        $ran[] = [$command, $given];

        return 2;
    });

    expect(Artisan::call('accounts:none', ['id' => 7]))->toBe(2)
        ->and($ran)->toBe([['accounts:none', ['id' => 7]]]);
});

it('expects that a service runs no command', function () {
    Artisan::shouldReceive('call')->never();

    expect((new Renamer)->rename(...))->toBeCallable();
});

it('runs a command by its class', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    expect(Artisan::call(RetitlesAccount::class, ['id' => $user->id, 'name' => 'Bob']))->toBe(0)
        ->and($user->fresh()->name)->toBe('Bob');
});

it('runs a command that the list hides by its class', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    expect(Artisan::call(QuietlyRetitlesAccount::class, ['id' => $user->id, 'name' => 'Bob']))->toBe(0)
        ->and($user->fresh()->name)->toBe('Bob');
});
