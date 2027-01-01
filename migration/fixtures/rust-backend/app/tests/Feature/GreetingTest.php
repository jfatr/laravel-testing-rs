<?php

use App\Jobs\GreetAccount;
use App\Models\User;
use Illuminate\Foundation\Testing\RefreshDatabase;
use Illuminate\Support\Facades\Queue;

uses(RefreshDatabase::class);

it('runs a job whose field has the name of the model', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    (new GreetAccount($user, 'Dear'))->handle();

    expect($user->fresh()->name)->toBe('Dear Ada');

    Queue::fake();
    GreetAccount::dispatch($user, 'Hello');
    Queue::assertPushed(GreetAccount::class, fn (GreetAccount $job) => $job->recipient->is($user) && $job->greeting === 'Hello');
});
