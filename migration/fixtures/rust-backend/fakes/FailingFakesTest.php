<?php

// Each case expects of a fake what the application didn't do: all of them fail, on PHP and on Rust.
use App\Jobs\CheckAccount;
use App\Jobs\SyncAccount;
use App\Mail\SeatFreedMail;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Mail\Mailable;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;

it('counts the pushed jobs', function () {
    Queue::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertPushed(SyncAccount::class, 2);
});

it('finds a pushed job', function () {
    Queue::fake();
    $this->postJson('/api/accounts', [])->assertUnprocessable();
    Queue::assertPushed(SyncAccount::class);
});

it('finds no pushed job', function () {
    Queue::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNothingPushed();
});

it('finds no pushed job of a batch', function () {
    Queue::fake();
    User::factory()->create();
    $this->postJson('/api/accounts/sync')->assertOk();
    Queue::assertNothingPushed();
});

it('finds in the queue a job of the bus', function () {
    Queue::fake();
    Bus::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertPushed(SyncAccount::class);
});

it('leaves to the queue a class with a leading backslash', function () {
    Queue::fake();
    Bus::fake(['\App\Jobs\SyncAccount']);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNothingPushed();
});

it('leaves to the queue a class with other letter case', function () {
    Queue::fake();
    Bus::fake(['app\jobs\SyncAccount']);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNothingPushed();
});

it('counts the dispatched jobs', function () {
    Bus::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Bus::assertDispatchedTimes(SyncAccount::class, 2);
});

it('counts every dispatch of a unique job', function () {
    Bus::fake();
    CheckAccount::dispatch(1);
    CheckAccount::dispatch(1);
    Bus::assertDispatchedTimes(CheckAccount::class, 2);
});

it('finds no dispatched job of a class', function () {
    Bus::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Bus::assertNotDispatched(SyncAccount::class);
});

it('counts the sent emails', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertSent(Welcome::class, 2);
});

it('finds no sent email of a class', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertNotSent(Welcome::class);
});

it('finds no sent email that has another name in Rust', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/free')->assertOk();
    Mail::assertNotSent(SeatFreedMail::class);
});

it('tells a sent email from a queued one', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertQueued(Welcome::class, 1);
});

it('finds no queued email of a class', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/welcome')->assertOk();
    Mail::assertNotQueued(Welcome::class);
});

it('finds no sent email of a parent class', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertNotSent(Mailable::class);
});

it('finds the email of another address', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertSent(Welcome::class, fn (Welcome $mail) => $mail->hasTo('grace@example.org'));
});

it('finds the notification of a user', function () {
    Notification::fake();
    [$user, $other] = User::factory()->count(2)->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertSentTo($other, AccountOpened::class);
});

it('finds the one notification of a user', function () {
    Notification::fake();
    [$user, $other] = User::factory()->count(2)->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertSentToOnce($other, AccountOpened::class);
});

it('takes no empty list of users', function () {
    Notification::fake();
    Notification::assertSentTo([], AccountOpened::class);
});

it('counts the notifications', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertCount(2);
});

it('finds no notification', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertNothingSent();
});

it('takes no empty start of a text', function () {
    $this->assertStringStartsWith('', 'abc');
});

it('takes no empty end of a text', function () {
    $this->assertStringEndsWith('', 'abc');
});

it('finds no notification of the class of an email', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertSentTo($user, 'App\Mail\AccountOpened');
});

it('fails with what the application reported of a page that broke', function () {
    $this->getJson('/api/rate')->assertOk();
});

it('waits for a line that the application does not write', function () {
    Log::shouldReceive('critical')->once();
    $this->getJson('/api/accounts')->assertOk();
});

it('fails in what it leaves for the end', function () {
    $this->beforeApplicationDestroyed(fn () => throw new RuntimeException('It ends badly.'));
    $this->getJson('/api/accounts')->assertOk();
});
