<?php

use App\Jobs\RenameAccount;
use App\Models\User;
use Illuminate\Bus\Dispatcher;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Bus;

// A test that fakes the bus for a part of it alone, and a token that goes for a part of its requests.
uses(RefreshDatabase::class);

it('runs the jobs again with the bus itself', function () {
    Bus::fake();
    $user = User::factory()->create(['name' => 'Ada']);
    $this->postJson("/api/accounts/{$user->id}/rename")->assertOk();
    Bus::assertDispatched(RenameAccount::class);
    expect($user->fresh()->name)->toBe('Ada');

    Bus::swap(app()->make(Dispatcher::class));
    $this->postJson("/api/accounts/{$user->id}/rename")->assertOk();
    expect($user->fresh()->name)->toBe('renamed');
});

it('leaves out the token that the test gave before', function () {
    $this->withToken('secret')->withHeader('X-Said', 'hello');
    expect($this->getJson('/api/echo')->json('token'))->toBe('Bearer secret');

    $answer = $this->withoutToken()->getJson('/api/echo');
    expect($answer->json('token'))->toBeNull()
        ->and($answer->json('header'))->toBe('hello');
});
