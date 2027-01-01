<?php

// What laravel-rust's fakes don't tell, such as the PHP object that a closure reads: all of them pass
// on PHP and need it on Rust.
use App\Data\Place;
use App\Data\Spot;
use App\Enums\Plan;
use App\Support\Drawer;
use App\Support\BusyTeller;
use App\Enums\Mood;
use App\Exceptions\SeatTaken;
use App\Http\Requests\RenameRequest;
use App\Jobs\AccountJob;
use App\Jobs\Archive\CloseAccount;
use App\Jobs\AuditAccount;
use App\Jobs\CheckAccount;
use App\Jobs\CountAccount;
use App\Jobs\ExportAccount;
use App\Jobs\SyncAccount;
use App\Jobs\TidyAccount;
use App\Listeners\RecordSync;
use App\Mail\Archive\Goodbye;
use App\Mail\OldWelcome;
use App\Mail\Welcome;
use App\Models\Alias;
use App\Models\Ribbon;
use App\Models\Chapter;
use App\Models\Dial;
use App\Models\Draft;
use App\Models\Label;
use App\Models\Gauge;
use App\Models\Keeper;
use App\Models\Keepsake;
use App\Models\Member;
use App\Models\Meter;
use App\Models\Owner;
use App\Models\Parcel;
use App\Models\Probe;
use App\Models\Reading;
use App\Models\SaidLetter;
use App\Models\Ticket;
use App\Models\User;
use App\Models\Visit;
use App\Notifications\AccountOpened;
use App\Notifications\Archive\AccountClosed;
use App\Services\OwnerNames;
use App\Support\Counter;
use App\Support\Till;
use Illuminate\Bus\ChainedBatch;
use Illuminate\Database\MultipleRecordsFoundException;
use Illuminate\Support\Collection;
use Illuminate\Support\Facades\Artisan;
use Illuminate\Support\Facades\Bus;
use Illuminate\Support\Facades\Context;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Log;
use Illuminate\Support\Facades\Mail;
use Illuminate\Support\Facades\Notification;
use Illuminate\Support\Facades\Queue;
use Illuminate\Support\Facades\Storage;
use Illuminate\Support\Facades\Validator;
use Illuminate\Support\Str;
use LaravelJsonApi\Testing\MakesJsonApiRequests;

uses(MakesJsonApiRequests::class);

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

it('sends an email whose class nothing in Rust says', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/leave')->assertOk();
    Mail::assertNotSent(Welcome::class);
});

it('sends an email that has no class in Rust', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/note')->assertOk();
    Mail::assertQueued(Welcome::class);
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

it('asks a function of the date that a logged query was given', function () {
    DB::enableQueryLog();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    $insert = collect(DB::getQueryLog())->first(fn ($query) => str_starts_with($query['query'], 'insert into "users"'));

    expect(Str::isUuid($insert['bindings'][3]))->toBeFalse();
});

it('asks for a level that the log of Rust does not have', function () {
    Log::spy();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();

    Log::shouldNotHaveReceived('critical');
});

it('pushes a job itself with the bus faked', function () {
    Queue::fake();
    Bus::fake();
    Queue::push(new CountAccount(1));

    Queue::assertCount(1);
});

it('has a file whose content says another type than its name', function () {
    Storage::fake('papers');
    $disk = Storage::disk('papers');
    $disk->put('card.txt', "BEGIN:VCARD\nVERSION:3.0\nEND:VCARD\n");

    expect($disk->mimeType('card.txt'))->toBe('text/vcard');
});

it('compares a whole log', function () {
    DB::enableQueryLog();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    $log = DB::getQueryLog();

    expect($log)->not->toBe([1]);
});

// These two need no PHP: the project has to register the class or its method.
it('makes a class that nobody registered', function () {
    expect(resolve(Counter::class))->toBeInstanceOf(Counter::class);
});

it('asks a registered class for a method that it lacks', function () {
    expect((new Till)->total(['ten' => 10, 'two' => 2]))->toBe(12);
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

it('asks a relation of a provider that reads its model', function () {
    expect(Member::factory()->create()->ownVisits()->count())->toBe(0);
});

it('has a title that a method of its own gives when there is none', function () {
    expect(SaidLetter::create(['title' => ['fr' => 'Salut']])->title)->toBe('untitled');
});

it('has a listener that changes what the application writes', function () {
    User::creating(function (User $user): void {
        $user->name = 'Grace';
    });
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated()->assertJsonPath('name', 'Grace');
});

it('has a function for a form that is not valid', function () {
    app()->afterResolving(RenameRequest::class, fn () => null);
    $this->putJson('/api/accounts/'.User::factory()->create()->id, [])->assertUnprocessable();
});

it('counts a query of the test', function () {
    $user = User::factory()->create();
    $this->expectsDatabaseQueryCount(1);
    $user->update(['name' => 'Grace']);
});

it('asks a question in a command that a helper does', function () {
    $this->artisan('accounts:greet', ['--ask' => true])->expectsQuestion('Name?', 'Ada')->assertSuccessful();
});

it('has the original value of a column with an accessor', function () {
    expect(Alias::create(['name' => 'ana', 'email' => 'ana@example.com'])->getOriginal())->toHaveKey('name');
});

it('has a service that only a function of a provider makes', function () {
    expect(Owner::create(['name' => '*x'])->name)->toBe('waxed *x');
});

it('has a double that leaves a method to its class', function () {
    $this->partialMock(OwnerNames::class);

    expect(Owner::create(['name' => '@x'])->name)->toBe('plain @x');
});

it('reads what the constructor of an exception keeps', function () {
    expect(fn () => throw new SeatTaken(4))->toThrow(function (SeatTaken $taken) {
        expect($taken->seat)->toBe(4);
    });
});

it('goes on with a query that was read in parts', function () {
    Owner::create(['name' => 'x']);
    $query = Owner::query();
    $query->each(fn ($owner) => $owner->name);

    expect($query->count())->toBe(1);
});

it('reads rows when it goes over them', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    $rows = User::query()->cursor();
    $user->update(['name' => 'Grace']);

    expect($rows->first()->name)->toBe('Grace');
});

it('makes a list of rows when it goes over them', function () {
    $user = User::factory()->create(['name' => 'Ada']);
    $names = User::query()->cursor()->map(fn (User $user) => $user->name);
    $user->update(['name' => 'Grace']);

    expect($names->all())->toBe(['Grace']);
});

it('has a function that gives rows to go over', function () {
    $rows = function () {
        return User::query()->lazy();
    };
    User::factory()->create();

    expect($rows()->count())->toBe(1);
});

it('reads a relation with more than a key', function (string $relation) {
    $gauge = Gauge::create(['name' => 'A']);

    expect($gauge->{$relation}()->count())->toBe(0);
})->with(['laterReadings', 'firstProbed', 'joinedReadings', 'readingsOfLanguage']);

it('reads what a function gives for none', function () {
    expect(Gauge::create(['name' => 'A'])->computedReading->label)->toBe('computed');
});

it('runs a method that begins as a relation', function () {
    expect(Gauge::create(['name' => 'A'])->forgetReadings())->toBe(0);
});

it('saves a model whose class keeps what it saves', function () {
    expect(Keepsake::create(['name' => 'Founder'])->exists)->toBeTrue();
});

it('deletes for good a model with a delete() of its own', function () {
    $keeper = Keeper::create(['name' => 'Ann']);

    expect($keeper->forceDelete())->toBeTrue();
});

it('adds to a row whose listener changes the model', function () {
    $draft = Draft::create(['name' => 'one', 'pages' => 1]);
    Draft::updating(function (Draft $draft): void {
        $draft->name = 'heard';
    });
    $draft->increment('pages');

    expect($draft->name)->toBe('heard')
        ->and($draft->fresh()->name)->toBe('one')
        ->and($draft->fresh()->pages)->toBe(2);
});

it('makes a row whose observer asks a service', function () {
    $chapter = Chapter::create(['name' => 'one']);

    expect($chapter->refresh()->pages)->toBe(7);
});

it('notifies one of two accounts with an address', function () {
    DB::statement('alter table users drop constraint users_email_unique');
    Notification::fake();
    $user = User::factory()->create();
    $other = User::factory()->create();
    $other->forceFill(['email' => $user->email])->save();
    $this->postJson('/api/accounts/'.$user->id.'/notify')->assertOk();

    Notification::assertNotSentTo($other, AccountOpened::class);
});

it('gets a row that is attached twice', function () {
    $draft = Draft::create(['name' => 'one']);
    $label = Label::create(['name' => 'a']);
    $draft->labels()->attach($label);
    $draft->labels()->attach($label);

    expect($draft->labels()->get())->toHaveCount(2);
});

it('finds two rows where one is attached twice', function () {
    $draft = Draft::create(['name' => 'one']);
    $label = Label::create(['name' => 'a']);
    $draft->labels()->attach($label);
    $draft->labels()->attach($label);

    expect(fn () => $draft->labels()->sole())->toThrow(MultipleRecordsFoundException::class);
});

it('finds the keys of a list as often as they are attached', function () {
    $draft = Draft::create(['name' => 'one']);
    $label = Label::create(['name' => 'a']);
    $draft->labels()->attach($label);
    $draft->labels()->attach($label);

    expect($draft->labels()->find([$label->id]))->toHaveCount(2);
});

it('asks whether a relation of $with is loaded', function () {
    $made = Parcel::create(['name' => 'one', 'owner_id' => Owner::create(['name' => 'ann'])->id]);

    expect($made->relationLoaded('sender'))->toBeFalse()
        ->and(Parcel::find($made->id)->relationLoaded('owner'))->toBeTrue();
});

it('writes the array of a model with $with', function () {
    $made = Parcel::create(['name' => 'one', 'owner_id' => Owner::create(['name' => 'ann'])->id]);

    expect(Parcel::find($made->id)->toArray())->toHaveKey('owner');
});

it('reads a column through a cast that reads its model', function () {
    expect(Ribbon::find(Ribbon::create(['name' => 'one', 'notes' => ['a']])->id)->notes)->toBe(['one', 'a']);
});

it('writes the null of JSON through a cast', function () {
    expect(Ticket::create(['name' => 'one', 'notes' => null])->getRawOriginal('notes'))->toBe('null');
});

it('compares a query with its copy', function () {
    $query = Owner::where('score', '>', 1);

    expect(clone $query)->toEqual($query);
});

it('compares lists of queries', function () {
    $query = Owner::where('score', '>', 1);

    expect([1, $query])->toEqualCanonicalizing([1, clone $query]);
});

it('looks for a query like another', function () {
    $query = Owner::where('score', '>', 1);

    expect($query == clone $query)->toBeTrue();
});

it('copies a request, whose parameters stay those of the first', function () {
    $request = $this->jsonApi()->sort('id');
    $copy = clone $request;
    $copy->sort('name');

    expect($request->get('/api/echo')->json('query'))->toBe('sort=name');
});

it('asks the application with something in the context', function () {
    Context::add('sealing', true);

    $this->getJson('/api/accounts')->assertOk();
});

it('reads the context after the application', function () {
    $this->getJson('/api/accounts')->assertOk();

    expect(Context::get('sealing'))->toBeNull();
});

it('signs an upload with a header of its own', function () {
    Storage::fake();
    Storage::disk()->buildTemporaryUploadUrlsUsing(fn (string $path) => ['url' => $path, 'headers' => ['X-Own' => 'yes']]);

    expect($this->postJson('/api/links/upload')->json('headers'))->toBe(['X-Own' => 'yes']);
});

it('asks with the groups of another query', function () {
    $owner = Owner::create(['name' => 'x']);
    $grouped = Owner::query()->select('id')->groupBy('id')->havingRaw('count(*) > 1');

    expect(Owner::whereIn('id', $grouped)->exists())->toBeFalse()
        ->and($owner->exists)->toBeTrue();
});

it('asks the id of a unique job that the one in Rust does not declare', function () {
    Bus::fake();
    CheckAccount::dispatch(1);
    CheckAccount::dispatch(2);
    Bus::assertDispatchedTimes(CheckAccount::class, 2);
});

it('waits for a unique job that the one in Rust does not declare', function () {
    Bus::fake();
    CheckAccount::dispatch(1);
    $this->travel(61)->seconds();
    CheckAccount::dispatch(1);
    Bus::assertDispatchedTimes(CheckAccount::class, 2);
});

it('dispatches a unique job without its lock', function () {
    Bus::fake();
    Bus::dispatch(new TidyAccount(1));
    Bus::dispatch(new TidyAccount(1));
    Bus::assertDispatchedTimes(TidyAccount::class, 2);
});

it('reads a collection that the application kept', function () {
    $this->postJson('/api/plates')->assertOk();

    expect(Cache::get('plates'))->toBeInstanceOf(Collection::class);
});

it('reads a collection that the application kept over an array of the test', function () {
    Cache::put('plates', ['one' => 'A1', 'two' => 'B2'], 60);
    $this->postJson('/api/plates')->assertOk();

    expect(is_array(Cache::get('plates')))->toBeFalse();
});

it('reads a case that the application kept over its value', function () {
    Cache::put('mood', 'good', 60);
    $this->postJson('/api/plates')->assertOk();

    expect(Cache::get('mood'))->toBe(Mood::Good);
});

it('keeps a date', function () {
    Cache::put('at', now(), 60);

    expect(Cache::get('at'))->toBeInstanceOf(DateTimeInterface::class);
});

it('expects no command of an application that has no place to say so', function () {
    Artisan::shouldReceive('call')->never();

    $this->getJson('/api/accounts')->assertOk();
});

it('sends the email of a notification, which is a mailable', function () {
    Mail::fake();
    $user = User::factory()->create();
    $this->postJson('/api/accounts/'.$user->id.'/take')->assertOk();
    Mail::assertNotSent(Welcome::class);
});

it('calls what the double of a class of the application leaves to it', function () {
    $till = new class extends Till { public function other(): int { return 3; } };
    expect($till->other())->toBe(3)->and($till->total([1, 2]))->toBe(3);
});

it('calls the parent of a double of the application', function () {
    $till = new class extends Till { public function both(array $coins): int { return parent::total($coins) + 1; } };
    expect($till->both([1, 2]))->toBe(4);
});

it('makes a double whose parent does more than keep what it gets', function () {
    $teller = new class('x') extends BusyTeller { public function open(): string { return 'mine'; } };
    expect($teller->open())->toBe('mine');
});

it('gives a double to the application', function () {
    $till = new class extends Till { public function total(array $coins): int { return 7; } };
    expect((new Drawer($till))->sum([1]))->toBe(7);
});

it('binds a double for the application', function () {
    app()->instance(Till::class, new class extends Till { public function total(array $coins): int { return 7; } });
    expect(app(Drawer::class)->sum([1]))->toBe(7);
});

it('computes a row with an object', function (object $thing, int $n) {
    expect($thing->a)->toBe($n);
})->with(array_map(fn ($n) => [(object) ['a' => $n], $n], range(1, 2)));

it('loses the fraction of a number', function () {
    $whole = fn (int $number) => $number;
    expect($whole('1.5'))->toBe(1);
});

it('asks whether the value of a case is one', function () {
    $is = fn ($value) => $value instanceof UnitEnum;
    expect($is(Plan::Free))->toBeTrue()->and($is('free'))->toBeFalse();
});

it('writes a property that is readonly', function () {
    $thing = new class { public function __construct(public readonly string $name = 'n') {} };
    expect(fn () => (new ReflectionProperty($thing, 'name'))->setValue($thing, 'm'))->toThrow(Error::class);
});

it('reads the constants of an enum', function () {
    expect((new ReflectionEnum(Plan::class))->getConstants())->toHaveKey('Free');
});

it('reads the properties of an object of the application', function () {
    expect(get_object_vars(new Till))->toBe([]);
});

it('makes data of a collection with the method that takes it', function () {
    expect(Place::from(collect(['a', 'b']))->name)->toBe('a+b');
});

it('makes data of a collection, which is no array', function () {
    expect(fn () => Spot::from(collect(['title' => 'here'])))->toThrow(Exception::class);
});

it('makes data of a collection in an array', function () {
    expect(Spot::from(['title' => 't', 'at' => collect(['x', 'y'])])->place->name)->toBe('x+y');
});

it('makes data of a number that no method takes', function () {
    expect(fn () => Place::from(3))->toThrow(Exception::class);
});

final class Steps
{
    public array $log = [];

    public function loud(): Generator
    {
        $this->log[] = 'a';
        yield 1;
        $this->log[] = 'b';
        yield 2;
    }

    public static function endless(): Generator
    {
        $i = 0;
        while (true) {
            yield $i++;
        }
    }

    public static function sent(): Generator
    {
        $got = yield 1;
        yield $got;
    }
}

it('leaves a generator that does more between the rounds', function () {
    $steps = new Steps;
    foreach ($steps->loud() as $step) {
        break;
    }
    expect($steps->log)->toBe(['a']);
});

it('leaves a generator without an end', function () {
    $seen = [];
    foreach (Steps::endless() as $n) {
        $seen[] = $n;
        if ($n === 3) {
            break;
        }
    }
    expect($seen)->toBe([0, 1, 2, 3]);
});

it('walks a generator that reads what it is sent', function () {
    expect(iterator_to_array(Steps::sent()))->toBe([1, null]);
});

it('calls a method of a generator', function () {
    expect(Steps::sent()->current())->toBe(1);
});

it('reads a file of PHP that runs code', function () {
    $read = fn () => require base_path('config/coded.php');

    expect($read()['a'])->toBe(2);
});

it('calls the parent of a double without a name, which only PHP has', function () {
    $till = new class extends Till
    {
        public function both(array $coins): int
        {
            return parent::total($coins) + 1;
        }
    };

    expect($till->both([1, 2]))->toBe(4);
});

it('tells an array of cases from one of their values', function () {
    expect([Plan::Free])->not->toBe(['free']);
});
