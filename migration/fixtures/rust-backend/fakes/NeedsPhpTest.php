<?php

// What laravel-rust's fakes don't tell, such as the PHP object that a closure reads: all of them pass
// on PHP and need it on Rust.
use App\Jobs\AccountJob;
use App\Jobs\Archive\CloseAccount;
use App\Jobs\AuditAccount;
use App\Jobs\ExportAccount;
use App\Jobs\SyncAccount;
use App\Listeners\RecordSync;
use App\Mail\Archive\Goodbye;
use App\Mail\OldWelcome;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use App\Notifications\Archive\AccountClosed;
use Illuminate\Bus\ChainedBatch;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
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
    Mail::assertSent(Welcome::class, fn (Welcome $mail) => $mail->hasTo('ada@example.org') && $mail->build()->subject === 'Welcome');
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

it('runs a job that is not queued', function () {
    Queue::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/audit')->assertOk();
    Queue::assertNotPushed(AuditAccount::class);
});

it('queues an email behind the bus', function () {
    Bus::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/welcome')->assertOk();
    Bus::assertNotDispatched(SyncAccount::class);
});

it('queues a listener behind the bus', function () {
    Bus::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/synced')->assertOk();
    Bus::assertNotDispatched(SyncAccount::class);
});

it('pushes a listener as another class', function () {
    Queue::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/synced')->assertOk();
    Queue::assertNotPushed(SyncAccount::class);
    Queue::assertNotPushed(RecordSync::class);
});

it('pushes a job with a name of its own', function () {
    Queue::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/export')->assertOk();
    Queue::assertPushed(ExportAccount::class, 1);
});

it('dispatches the batch that starts a chain', function () {
    Bus::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/sync')->assertOk();
    Bus::assertNotDispatched(SyncAccount::class);
    Bus::assertDispatched(ChainedBatch::class);
});

it('fakes the bus after a batch', function () {
    Queue::fake();
    User::factory()->create();
    $this->postJson('/api/accounts/sync')->assertOk();
    Bus::fake();
    Bus::assertNothingDispatched();
});

it('fakes the bus again after a unique job', function () {
    Bus::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Bus::fake();
    Bus::assertNothingDispatched();
});

it('pushes the other job of one short name', function () {
    Queue::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/close')->assertOk();
    Queue::assertNotPushed(CloseAccount::class);
});

it('sends the other email of one short name', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/close')->assertOk();
    Mail::assertNotSent(Goodbye::class);
});

it('sends an email by an alias of its class', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertSent(OldWelcome::class);
});

it('sends the other notification of one short name', function () {
    Notification::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/close')->assertOk();
    Notification::assertNotSentTo($user, AccountClosed::class);
});

it('runs a command that the application in Rust does not have', function () {
    $this->artisan('inspire')->assertSuccessful();
});

it('reads the date that a logged query was given', function () {
    DB::enableQueryLog();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    $log = DB::getQueryLog();
    $insert = collect($log)->first(fn ($query) => str_starts_with($query['query'], 'insert into "users"'));

    expect($insert['bindings'])->not->toBeEmpty();
});

it('compares a whole log', function () {
    DB::enableQueryLog();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    $log = DB::getQueryLog();

    expect($log)->not->toBe([1]);
});
