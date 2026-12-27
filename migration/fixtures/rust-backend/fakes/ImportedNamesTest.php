<?php

// As FailingFakesTest: each case fails, on PHP and on Rust. The classes it imports have the short
// name of the ones that the application uses, and PHP tells them apart.
use App\Mail\AccountOpened;
use app\jobs\SyncAccount;
use App\Models\User;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;

it('leaves to the queue an import with other letter case', function () {
    Queue::fake();
    Bus::fake([SyncAccount::class]);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNothingPushed();
});

it('finds no notification of an imported email', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertSentTo($user, AccountOpened::class);
});
