<?php

use App\Exceptions\NotEnoughSeats;
use App\Http\Requests\RenameRequest;
use App\Jobs\AccountJob;
use App\Jobs\CheckAccount;
use App\Jobs\CloseCount;
use App\Jobs\CountAccount;
use App\Jobs\RefreshAccount;
use App\Jobs\RenameAccount;
use App\Jobs\SyncAccount;
use App\Jobs\TidyAccount;
use App\Jobs\WarnAccount;
use App\Jobs\WarnAccountAgain;
use App\Mail\Archive\AccountMail;
use App\Mail\SeatFreedMail;
use App\Mail\Welcome;
use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Http\Request;
use Illuminate\Mail\Mailable;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Http;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Process;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Str;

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

it('tries a job without a limit until its time ends', function () {
    expect((new CountAccount(1))->tries)->toBe(0);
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

it('dispatches again a unique job whose time has passed', function () {
    Bus::fake();

    TidyAccount::dispatch(1);
    TidyAccount::dispatch(1);
    dispatch(new TidyAccount(2));
    Bus::assertDispatchedTimes(TidyAccount::class, 2);

    $this->travel(61)->seconds();
    TidyAccount::dispatch(1);
    Bus::assertDispatchedTimes(TidyAccount::class, 3);
});

it('dispatches once what only the one that queues it in Rust knows to be unique', function () {
    Bus::fake();

    CheckAccount::dispatch(1);
    CheckAccount::dispatch(1);

    Bus::assertDispatched(CheckAccount::class);
    Bus::assertDispatchedTimes(CheckAccount::class, 1);
});

it('tells a unique job by its id until another fake of the queue', function () {
    Queue::fake();

    RefreshAccount::dispatch(1, 'late');
    RefreshAccount::dispatch(1, 'asked');
    RefreshAccount::dispatch(2, 'late');
    Queue::assertPushed(RefreshAccount::class, 2);

    Queue::fake();
    RefreshAccount::dispatch(1, 'asked');
    Queue::assertPushed(RefreshAccount::class, 1);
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

it('sends an email that has another name in Rust', function () {
    Mail::fake();
    $user = User::factory()->create();

    $this->postJson('/api/accounts/'.$user->id.'/free')->assertOk();

    Mail::assertSent(SeatFreedMail::class, 1);
    Mail::assertNotSent(Welcome::class);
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
    $this->get('/api/trace', ['X-Trace' => ['one', false]])->assertOk()->assertExactJson(['trace' => 'one']);
});

it('compares objects and keys as PHPUnit does', function () {
    $this->assertEquals((object) ['a' => 5, 'b' => 1], (object) ['b' => 1, 'a' => '5']);
    $this->assertNotEquals((object) ['a' => 5, 'b' => 1], (object) ['a' => 5]);
    $this->assertNotEquals((object) ['a' => 5], (object) ['a' => 6]);
    $this->assertArrayHasKey('1', ['a', 'b']);
    $this->assertArrayNotHasKey('01', ['a', 'b']);
    $this->assertStringStartsWith('a', 'abc');
    $this->assertStringEndsWith('c', 'abc');
});

it('keeps what a job did to the queue that the test fakes', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    $job = (new RenameAccount($user->id, 'Grace'))->withFakeQueueInteractions();
    $job->assertNotFailed();
    $job->assertNotReleased();
    $job->handle();
    $job->assertNotFailed();
    $job->assertNotDeleted();
    $missing = (new RenameAccount(0, 'Grace'))->withFakeQueueInteractions();

    expect($user->fresh()->name)->toBe('Grace')
        ->and(fn () => $missing->handle())->toThrow(Exception::class);
    $missing->assertNotFailed();
});

it('knows the class of an error that the application says without its namespace', function () {
    $rename = fn () => (new RenameAccount(User::factory()->create()->id, ''))->handle();

    expect($rename)->toThrow(NotEnoughSeats::class, 'Nobody is called so.')
        ->and($rename)->toThrow(RuntimeException::class);
});

it('asks the function that says whether a job is dispatched', function () {
    Queue::fake();
    RenameAccount::dispatchIf(fn () => false, 1, 'Ada');
    RenameAccount::dispatchUnless(fn () => true, 1, 'Ada');
    Queue::assertNothingPushed();
    RenameAccount::dispatchIf(fn (RenameAccount $job) => $job->id === 1, 1, 'Ada');
    Queue::assertPushed(RenameAccount::class, 1);
});

it('reads a request that the test makes', function () {
    $secure = Request::create('https://shop.test/x?b=1');
    $json = Request::create('/?a=1&c=3', 'GET', [], [], [], ['CONTENT_TYPE' => 'application/json'], '{"a":2}');

    expect($secure->fullUrl())->toBe('https://shop.test/x?b=1')
        ->and($secure->getSchemeAndHttpHost())->toBe('https://shop.test')
        ->and($secure->getPort())->toBe(443)
        ->and($json->input('a'))->toBe(2)
        ->and($json->input('c'))->toBe('3');
});

it('has the host that the header of a request says', function () {
    $usual = Request::create('https://Shop.test:443/x');
    $named = Request::create('/x', 'GET', [], [], [], ['HTTP_HOST' => 'own.test:8080', 'HTTPS' => 'on']);
    $both = Request::create('http://shop.test/x', 'GET', [], [], [], ['HTTP_HOST' => 'own.test', 'HTTPS' => 'on', 'SERVER_PORT' => 8080]);

    expect([$usual->headers->get('host'), $usual->getHttpHost(), $usual->url()])->toBe(['Shop.test:443', 'shop.test', 'https://shop.test/x'])
        ->and([$named->getHost(), $named->getPort(), $named->url()])->toBe(['own.test', 8080, 'https://own.test:8080/x'])
        ->and([$both->getHttpHost(), $both->getPort(), $both->url()])->toBe(['shop.test', 80, 'http://shop.test/x']);

    $both->headers->set('host', 'other.test');
    expect([$both->getHost(), $both->url(), $both->fullUrl()])->toBe(['other.test', 'http://other.test/x', 'http://other.test/x']);
});

it('tells a null of a request from what it lacks', function () {
    $request = Request::create('/', 'GET', ['a' => null, 'e' => '', 's' => ' ', 'z' => ['b' => 1], 'l' => [['id' => 1], ['id' => 2]], 'f' => false, 'n' => []]);

    expect([$request->input('a', 'x'), $request->query('a', 'x'), $request->get('a', 'x')])->toBe([null, 'x', null])
        ->and([$request->input('z.b', 'x'), $request->query('z.b', 'x'), $request->get('z.b', 'x')])->toBe([1, 'x', 'x'])
        ->and([$request->input('none', 'x'), $request->input('l.*.id')])->toBe(['x', [1, 2]])
        ->and(array_map(fn (string $key) => $request->has($key), ['a', 'e', 'z.b', 'none', 'l.*.id', 'l.{first}.id']))->toBe([true, true, true, false, false, false])
        ->and(array_map(fn (string $key) => $request->filled($key), ['a', 'e', 's', 'z.b', 'none', 'f', 'n']))->toBe([false, false, false, true, false, true, true]);
});

it('runs a function for each request with a form that is valid', function () {
    $ran = 0;
    app()->afterResolving(RenameRequest::class, function () use (&$ran) {
        $ran++;
    });
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    expect($ran)->toBe(0);
    $user = User::sole();
    $this->putJson('/api/accounts/'.$user->id, ['name' => 'Grace'])->assertOk();
    expect($ran)->toBe(1);
    $this->putJson('/api/accounts/'.$user->id, ['name' => 'Alan'])->assertOk();
    DB::transaction(fn () => dispatch_sync(new RenameAccount($user->id, 'Edsger')));

    expect($ran)->toBe(2)
        ->and($user->refresh()->name)->toBe('Edsger');
});

it('answers the last fake of a process', function () {
    Process::preventStrayProcesses();
    $this->getJson('/api/said')->assertJsonPath('said', "real\n");
    Process::fake(['echo*' => 'first']);
    Process::fake(['echo*' => Process::result(['one', 'two'])]);
    $this->getJson('/api/said')->assertJsonPath('said', "one\ntwo\n");
    Process::fake(['echo*' => Process::sequence([['one', 'two']])]);
    $this->getJson('/api/said')->assertJsonPath('said', "one\ntwo\n");
    Process::fake();
    $this->getJson('/api/said')->assertJsonPath('said', '');
});

it('has the original value of each column with its cast', function () {
    $user = User::factory()->verified()->create();

    expect($user->getOriginal()['email_verified_at']->format('Y-m-d'))->toBe('2026-01-02')
        ->and($user->getOriginal()['name'])->toBe($user->name);
});

it('has the address of one request alone', function () {
    $this->call('GET', '/api/ip', [], [], [], ['REMOTE_ADDR' => '10.1.2.3'])->assertOk()->assertJsonPath('ip', '10.1.2.3');
    $this->getJson('/api/ip')->assertOk()->assertJsonPath('ip', '127.0.0.1');
});

it('sends each byte of a body', function () {
    $body = hex2bin('fffe0061');

    $this->call('POST', '/api/bytes', [], [], [], ['CONTENT_TYPE' => 'application/octet-stream'], $body)->assertOk()->assertExactJson(['length' => 4, 'hex' => 'fffe0061']);
});

it('reads what it wrote to the log itself', function () {
    Log::spy();
    Log::warning('full', []);
    Log::info('said');
    Log::critical('down');

    Log::shouldHaveReceived('warning')->with('full', [])->once();
    Log::shouldHaveReceived('info')->with('said')->once();
    Log::shouldHaveReceived('critical')->once();
    Log::shouldNotHaveReceived('warning', ['full']);
});

it('pushes a job to the queue itself', function () {
    Queue::fake();
    Queue::push(new RenameAccount(1, 'Grace'));

    Queue::assertPushed(RenameAccount::class, 1);
    Queue::assertCount(1);
});

it('reads the responses that it gave to the application', function () {
    Http::fake(['rates.test/*' => Http::response(['eur' => 2])]);
    $this->getJson('/api/rate')->assertOk();
    $response = Http::recorded()[0][1];

    expect([$response->status(), $response->json('eur'), $response->successful()])->toBe([200, 2, true])
        ->and(Http::recorded(fn ($request, $response) => $response->failed()))->toHaveCount(0)
        ->and(Http::recorded(fn ($request, $response) => $response->json() === ['eur' => 2]))->toHaveCount(1);
});

it('has no response of a connection that failed', function () {
    Http::fake(['rates.test/*' => Http::failedConnection()]);
    $this->getJson('/api/rate')->assertStatus(500);

    expect(Http::recorded()[0][1])->toBeNull();
});

it('knows which request got no response', function () {
    Http::fake(['rates.test/yesterday' => Http::failedConnection(), 'rates.test/*' => Http::response(['eur' => 2])]);
    $this->getJson('/api/rates')->assertOk()->assertExactJson([false, true]);

    expect(Http::recorded()[0][1])->toBeNull()
        ->and(Http::recorded()[1][1]->json('eur'))->toBe(2);
});

it('sends the email of a notification, which is no mailable', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/open')->assertOk();

    Mail::assertNotSent(SeatFreedMail::class);
});

it('runs and queues each of two jobs that are one in Rust', function () {
    Queue::fake();
    $user = User::factory()->create();
    (new WarnAccountAgain($user->id))->handle();
    expect($user->refresh()->name)->toBe('warned again');
    (new WarnAccount($user->id))->handle();
    expect($user->refresh()->name)->toBe('warned');

    Queue::push(new WarnAccountAgain($user->id));
    Queue::assertPushed(WarnAccountAgain::class, 1);
    Queue::assertNotPushed(WarnAccount::class);
});

it('runs a command that a helper does', function () {
    $this->artisan('accounts:greet')->assertExitCode(0);
});

it('sends a request inside a transaction of its own', function () {
    $status = DB::transaction(function () {
        User::factory()->create(['name' => 'Ada']);

        return $this->postJson('/api/accounts', ['name' => 'Grace', 'email' => 'grace@example.org'])->status();
    });
    $undo = fn () => DB::transaction(function () {
        $this->putJson('/api/accounts/'.User::query()->where('name', 'Grace')->value('id'), ['name' => 'Joan'])->assertOk();
        expect(User::query()->where('name', 'Joan')->exists())->toBeTrue();
        throw new RuntimeException('undone');
    });

    expect($status)->toBe(201)
        ->and($undo)->toThrow(RuntimeException::class, 'undone')
        ->and(User::query()->orderBy('id')->pluck('name')->all())->toBe(['Ada', 'Grace']);
});

it('runs a command inside a transaction of its own', function () {
    $user = DB::transaction(function () {
        $user = User::factory()->create(['name' => 'Ada']);
        $this->artisan('accounts:rename', ['id' => $user->id, 'name' => 'Grace'])->assertExitCode(0);

        return $user;
    });
    $undo = fn () => DB::transaction(function () use ($user) {
        $this->artisan('accounts:rename', ['id' => $user->id, 'name' => 'Joan'])->assertExitCode(0);
        expect($user->fresh()->name)->toBe('Joan');
        throw new RuntimeException('undone');
    });

    expect($undo)->toThrow(RuntimeException::class, 'undone')
        ->and($user->fresh()->name)->toBe('Grace');
});

it('answers one after the other with the list that a sequence begins with', function () {
    Http::fake(['rates.test/*' => Http::sequence([Http::response(['eur' => 7]), Http::response(['eur' => 8])])
        ->push(['eur' => 9])
        ->whenEmpty(Http::response(['eur' => 0]))]);

    $read = array_map(fn () => $this->getJson('/api/rate')->assertOk()->json('eur'), range(1, 4));

    expect($read)->toBe([7, 8, 9, 0]);
});

it('writes in Latin letters what has no others', function () {
    expect(Str::transliterate('ann.1+a@b.test|127.0.0.1'))->toBe('ann.1+a@b.test|127.0.0.1');
});
