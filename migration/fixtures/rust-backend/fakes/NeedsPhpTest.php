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
use App\Models\Dial;
use App\Models\Meter;
use App\Models\Owner;
use App\Models\Probe;
use App\Models\Reading;
use App\Models\SaidLetter;
use App\Models\User;
use App\Models\Visit;
use App\Notifications\AccountOpened;
use App\Notifications\Archive\AccountClosed;
use App\Services\OwnerNames;
use Illuminate\Bus\ChainedBatch;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Facades\Validator;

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

it('gives its dates to a model that has them off', function () {
    $visit = new Visit;
    $visit->timestamps = true;

    expect($visit->usesTimestamps())->toBeTrue();
});

it('has a rule with a parameter', function (mixed $value, string $rules, bool $passes) {
    expect(Validator::make(['tags' => $value], ['tags' => $rules])->passes())->toBe($passes);
})->with([
    'keys' => [['b' => 1], 'array:a', false],
    'strict' => [1, 'boolean:strict', false],
    'no values' => [null, 'in', false],
    'no other field' => [null, 'required_without', true],
]);

it('has a message that writes its field in another way', function () {
    expect(Validator::make(['open' => 'x'], ['open' => 'boolean'])->errors()->first('open'))->toBe('El campo OPEN debe ser sí o no.');
});

it('has a message for each field with such a name', function () {
    expect(Validator::make(['zip_code' => 'abc'], ['zip_code' => 'max:2'])->errors()->first('zip_code'))->toBe('Un código corto.');
});

it('asks for the one of many in the way of a package', function () {
    $dial = Dial::create(['name' => 'A']);
    foreach (['paid', 'free'] as $kind) {
        Reading::create(['meter_id' => $dial->id, 'probe_id' => Probe::create(['meter_id' => $dial->id])->id, 'owner_id' => $dial->id, 'owner_type' => Meter::class, 'label' => $kind, 'kind' => $kind]);
    }

    expect(Dial::whereHas('newestReading', fn ($query) => $query->where('kind', 'paid'))->count())->toBe(1);
});

it('finds the one of many of the days before', function () {
    expect(Meter::create(['name' => 'A'])->pastReading)->toBeNull();
});

it('has a title that a method of its own gives when there is none', function () {
    expect(SaidLetter::create(['title' => ['fr' => 'Salut']])->title)->toBe('untitled');
});

it('has a service that only a function of a provider makes', function () {
    expect(Owner::create(['name' => '*x'])->name)->toBe('waxed *x');
});

it('has a double that leaves a method to its class', function () {
    $this->partialMock(OwnerNames::class);

    expect(Owner::create(['name' => '@x'])->name)->toBe('plain @x');
});
