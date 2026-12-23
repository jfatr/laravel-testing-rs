<?php

use App\Models\User;
use App\Support\Accounts;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;

it('opens an account', function () {
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])
        ->assertCreated()
        ->assertJsonPath('name', 'Ada');

    $this->assertDatabaseHas('users', ['email' => 'ada@example.org', 'name' => 'Ada']);
    $this->assertDatabaseCount('users', 1);
});

it('starts each case without the rows of another', function () {
    $this->assertDatabaseCount('users', 0);

    User::factory()->count(3)->create();

    $this->getJson('/api/accounts')->assertOk()->assertJsonPath('count', 3);
});

it('says in the language of the application what is wrong', function () {
    $this->postJson('/api/accounts', ['email' => 'nobody'])
        ->assertUnprocessable()
        ->assertJsonValidationErrors([
            'name' => 'El campo name es obligatorio.',
            'email' => 'El campo email debe ser un correo válido.',
        ]);

    $this->assertDatabaseCount('users', 0);
});

it('queues a unique job once', function () {
    Queue::fake();

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Queue::assertCount(1);
});

it('dispatches nothing for a rejected account', function () {
    Bus::fake();

    $this->postJson('/api/accounts', [])->assertUnprocessable();

    Bus::assertNothingDispatched();
});

it('sends the welcome email', function () {
    Mail::fake();

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Mail::assertSentCount(1);
    Mail::assertNothingQueued();
});

it('notifies the account', function () {
    Notification::fake();
    $user = User::factory()->create();

    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();

    Accounts::assertNotified($user);
});

it('asks the rates service', function () {
    Http::fake(['rates.test/*' => Http::response(['eur' => 2])]);

    $this->getJson('/api/rate')->assertOk()->assertJsonPath('eur', 2);

    Http::assertSentCount(1);
});
