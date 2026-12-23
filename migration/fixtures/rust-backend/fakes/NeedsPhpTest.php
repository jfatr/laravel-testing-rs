<?php

// What laravel-rust's fakes don't tell, such as the PHP object that a closure reads: all of them pass
// on PHP and need it on Rust.
use App\Jobs\AccountJob;
use App\Jobs\SyncAccount;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;

it('reads a pushed job', function () {
    Queue::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertPushed(SyncAccount::class, fn (SyncAccount $job) => $job->id > 0);
});

it('reads a dispatched job', function () {
    Bus::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Bus::assertDispatched(SyncAccount::class, fn (SyncAccount $job) => $job->id > 0);
});

it('reads a sent email', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertSent(Welcome::class, fn (Welcome $mail) => $mail->hasTo('ada@example.org'));
});

it('reads a notification', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();
    Notification::assertSentTo($user, AccountOpened::class, fn (AccountOpened $opened, array $channels) => $channels === ['mail']);
});

it('runs the jobs of a parent class', function () {
    Queue::fakeExcept([AccountJob::class]);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNotPushed(SyncAccount::class);
});

it('finds a parent class whatever its case', function () {
    Queue::fakeExcept(['app\jobs\accountjob']);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::assertNotPushed(SyncAccount::class);
});

it('fakes no job of a parent class with the bus', function () {
    Bus::fake([AccountJob::class]);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Bus::assertNotDispatched(SyncAccount::class);
});

it('runs the jobs a replaced fake left out', function () {
    Queue::fakeExcept([AccountJob::class]);
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Queue::fake();
    Queue::assertNothingPushed();
});
