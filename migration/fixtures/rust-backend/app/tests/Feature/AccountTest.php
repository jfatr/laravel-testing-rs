<?php

use App\Jobs\AccountJob;
use App\Jobs\CloseCount;
use App\Jobs\CountAccount;
use App\Jobs\RenameAccount;
use App\Jobs\SyncAccount;
use App\Mail\Archive\AccountMail;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Mail\Mailable;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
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

it('makes an account with a state of its factory', function () {
    $this->account = User::factory()->verified()->state(['name' => 'Ada'])->create();
    User::factory()->verified()->create(['name' => $this->account->name, 'email' => 'ada@example.org']);

    expect($this->account->fresh()->name)->toBe('Ada');
    $this->assertDatabaseHas('users', ['id' => $this->account->getKey(), 'email_verified_at' => '2026-01-02 03:04:05']);
    $this->assertDatabaseCount('users', 2);
    $this->account->delete();
    $this->assertDatabaseMissing('users', ['id' => $this->account->getRouteKey()]);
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

    Queue::assertPushed(SyncAccount::class);
    Queue::assertPushed(SyncAccount::class, 1);
    Queue::assertCount(1);
});

it('fakes the jobs of a parent class', function () {
    Queue::fake([AccountJob::class]);

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Queue::assertPushed(SyncAccount::class, 1);
});

it('dispatches a unique job once', function () {
    Bus::fake();

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Bus::assertDispatched(SyncAccount::class);
    Bus::assertDispatchedTimes(SyncAccount::class, 1);
});

it('pushes the jobs of a batch', function () {
    Queue::fake();
    User::factory()->count(2)->create();

    $this->postJson('/api/accounts/sync')->assertOk();

    Queue::assertPushed(SyncAccount::class, 2);
    Queue::assertCount(2);
});

it('keeps a batch apart from the dispatched jobs', function () {
    Bus::fake();
    User::factory()->count(2)->create();

    $this->postJson('/api/accounts/sync')->assertOk();

    Bus::assertNotDispatched(SyncAccount::class);
    Bus::assertNothingDispatched();
});

it('keeps every batch, whatever jobs the fake is of', function () {
    Bus::fake([SyncAccount::class]);
    User::factory()->count(2)->create();

    $this->postJson('/api/accounts/count')->assertOk();

    Bus::assertNotDispatched(CountAccount::class);
    Bus::assertNotDispatched(CloseCount::class);
    Bus::assertNothingDispatched();
});

it('dispatches to the bus what the queue then does not get', function () {
    Queue::fake();
    Bus::fake();

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Bus::assertDispatched(SyncAccount::class, 1);
    Queue::assertNotPushed(SyncAccount::class);
    Queue::assertNothingPushed();
});

it('dispatches nothing for a rejected account', function () {
    Bus::fake();

    $this->postJson('/api/accounts', [])->assertUnprocessable();

    Bus::assertNotDispatched(SyncAccount::class);
    Bus::assertNothingDispatched();
});

it('queues and sends nothing for a rejected account', function () {
    Queue::fake();
    Mail::fake();
    Notification::fake();

    $this->postJson('/api/accounts', [])->assertUnprocessable();

    Queue::assertNothingPushed();
    Mail::assertNotSent(Welcome::class);
    Notification::assertNothingSent();
});

it('sends the welcome email', function () {
    Mail::fake();

    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Mail::assertSent(Welcome::class, 1);
    Mail::assertSent(Mailable::class, 1);
    Mail::assertNotQueued(Welcome::class);
    Mail::assertSentCount(1);
    Mail::assertNothingQueued();
});

it('tells two parents of one short name', function () {
    Mail::fake();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    Mail::assertNotSent(AccountMail::class);
});

it('queues the welcome email', function () {
    Mail::fake();
    $user = User::factory()->create();

    $this->postJson('/api/accounts/'.$user->id.'/welcome')->assertOk();

    Mail::assertQueued(Welcome::class, 1);
    Mail::assertQueuedCount(1);
    Mail::assertNotSent(Welcome::class);
    Mail::assertNothingSent();
});

it('notifies the account', function () {
    Notification::fake();
    $user = User::factory()->create();

    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();

    Notification::assertSentTo($user, AccountOpened::class);
    Notification::assertSentToTimes($user, AccountOpened::class);
    Notification::assertSentToOnce($user, AccountOpened::class);
    Notification::assertCount(1);
});

it('asks the rates service', function () {
    Http::fake(['rates.test/*' => Http::response(['eur' => 2])]);

    $this->getJson('/api/rate')->assertOk()->assertJsonPath('eur', 2);

    Http::assertSentCount(1);
});

it('sends the dates of a variable as JSON has them', function () {
    $end = now()->setDate(2026, 1, 31)->endOfDay();
    $dates = ['from' => $end->copy()->startOfDay(), 'to' => $end];

    $this->postJson('/api/accounts', ['name' => $dates['to'], 'email' => 'ann@example.com'])
        ->assertCreated()
        ->assertJsonPath('name', $end->toJSON());
    expect($end->toJSON())->toEndWith('.999999Z')
        ->and($dates['to']->format('u'))->toBe('999999')
        ->and($dates['from']->format('H:i:s.u'))->toBe('00:00:00.000000');
    $this->travelTo($end);
    expect(now()->eq($end))->toBeTrue();
});

it('compares values as PHPUnit does', function () {
    $row = ['id' => '10', 'at' => null];

    expect($row)->toEqual(['at' => 0, 'id' => 10])
        ->and($row)->not->toEqual(['id' => '10', 'at' => []])
        ->and([$row, ['id' => 9]])->toEqualCanonicalizing([['id' => 9], $row])
        ->and(['a', '1'])->toEqualCanonicalizing([1, 'a'])
        ->and([1, 1, 2])->not->toEqualCanonicalizing([1, 2, 2]);
});

it('keeps what a step puts in a collection', function () {
    $some = collect([1]);
    $same = $some;
    $other = collect([1]);
    $some->push(2);
    $last = $same->pop();
    $some->prepend(0);

    expect($last)->toBe(2)
        ->and($same->all())->toBe([0, 1])
        ->and($other->all())->toBe([1]);
});

it('runs a job with what the container gives it', function () {
    $user = User::factory()->create(['name' => 'Ada']);

    app()->call(new RenameAccount($user->id, 'Grace')->handle(...));
    expect($user->fresh()->name)->toBe('Grace');
    app()->call([new RenameAccount($user->id, 'Joan'), 'handle']);
    expect($user->fresh()->name)->toBe('Joan');
});

it('undoes what a transaction that it began wrote', function () {
    DB::beginTransaction();
    User::factory()->create(['name' => 'Ada']);
    DB::beginTransaction();
    User::factory()->create(['name' => 'Grace']);
    DB::rollBack();
    $inside = User::query()->pluck('name')->all();
    $open = DB::transactionLevel();
    DB::commit();
    DB::connection()->beginTransaction();
    User::query()->delete();
    DB::connection()->rollBack();

    expect($inside)->toBe(['Ada'])
        ->and($open - DB::transactionLevel())->toBe(1)
        ->and(User::query()->count())->toBe(1);
});

it('looks for the rows of another query with SQL of its own', function () {
    $ada = User::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org']);
    User::factory()->create(['name' => 'Grace', 'email' => 'grace@example.com']);
    $own = User::query()->select('id')->whereRaw("email = lower(name) || ?", ['@example.org']);

    expect(User::query()->whereIn('id', $own)->pluck('id')->all())->toBe([$ada->id])
        ->and(User::query()->whereNot(fn ($query) => $query->where('name', 'Ada')->where('email', 'like', '%.org'))->pluck('name')->all())->toBe(['Grace'])
        ->and((new User)->getConnectionName())->toBeNull();
});

it('copies the rows that another query finds once', function () {
    User::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org']);
    User::factory()->create(['name' => 'Ada', 'email' => 'other@example.org']);
    User::factory()->create(['name' => 'Grace', 'email' => 'grace@example.com']);
    $source = DB::table('users')->selectRaw("lower(name) || '@copy.org'")->addSelect(['name'])->selectRaw('CAST(? AS TEXT)', ['none'])->where('email', 'like', '%.org')->distinct();
    $first = DB::table('users')->insertOrIgnoreUsing(['email', 'name', 'password'], $source);
    $again = DB::table('users')->insertOrIgnoreUsing(['email', 'name', 'password'], $source);

    expect([$first, $again])->toBe([1, 0])
        ->and(User::query()->where('email', 'ada@copy.org')->value('name'))->toBe('Ada')
        ->and(User::query()->distinct()->count('name'))->toBe(2)
        ->and(User::query()->count('name'))->toBe(4)
        ->and(User::query()->distinct()->orderBy('name')->pluck('name')->all())->toBe(['Ada', 'Grace']);
});

it('changes the items of an array with a function that takes them by reference', function () {
    $ids = ['@ada' => 7];
    $payload = ['id' => '@ada', 'in' => ['ids' => ['@ada', '@grace']]];
    array_walk_recursive($payload, function (mixed &$value) use ($ids): void {
        if (is_string($value) && array_key_exists($value, $ids)) {
            $value = $ids[$value];
        }
    });

    expect($payload)->toBe(['id' => 7, 'in' => ['ids' => [7, '@grace']]]);
});

it('tells the listeners of the copy of a model', function () {
    User::replicating(function (User $copy): void {
        $copy->name = "Copy of $copy->name";
    });
    $user = User::factory()->create(['name' => 'Ada', 'email' => 'ada@example.org'])->setRelation('partner', 'Grace');
    $copy = $user->replicate(['email']);

    expect($copy->name)->toBe('Copy of Ada')
        ->and($copy->email)->toBeNull()
        ->and($copy->exists)->toBeFalse()
        ->and($copy->relationLoaded('partner'))->toBeTrue()
        ->and($user->name)->toBe('Ada');
});

it('sends a header with a list of values', function () {
    $this->get('/api/accounts', ['X-Trace' => ['one', false]])->assertOk();
});
