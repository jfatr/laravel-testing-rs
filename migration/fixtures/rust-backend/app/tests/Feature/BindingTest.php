<?php

// What the container makes of the classes of the test, and which service of Laravel it gives for a name.
use App\Services\Greeter;
use Illuminate\Contracts\Cache\Repository as CacheRepository;
use Illuminate\Contracts\Config\Repository as ConfigRepository;
use Illuminate\Contracts\Encryption\Encrypter;
use Illuminate\Contracts\Hashing\Hasher;
use Illuminate\Contracts\Routing\UrlGenerator;
use Illuminate\Contracts\Validation\Factory as ValidationFactory;
use Illuminate\Support\Facades\Cache;
use Illuminate\Support\Facades\Hash;

class Clapper
{
    public function __construct(public string $sound = 'dong') {}

    public function hit(): string
    {
        return $this->sound;
    }
}

class SoftClapper extends Clapper
{
    public function hit(): string
    {
        return 'ding';
    }
}

class Bell
{
    public function __construct(private Clapper $clapper, private int $times = 2) {}

    public function ring(): string
    {
        return implode(' ', array_fill(0, $this->times, $this->clapper->hit()));
    }
}

it('builds a class with what the container gives it', function () {
    expect(app()->build(Bell::class)->ring())->toBe('dong dong')
        ->and($this->app->build(fn ($app) => $app->make(Clapper::class)->hit()))->toBe('dong');
});

it('binds a class in the place of another, which is still built as it is', function () {
    app()->bind(Clapper::class, SoftClapper::class);

    expect(app(Clapper::class)->hit())->toBe('ding')
        ->and(app(Bell::class)->ring())->toBe('ding ding')
        ->and(app()->build(Clapper::class)->hit())->toBe('dong');
});

it('binds a class to itself', function () {
    app()->singleton(Clapper::class);
    app()->bind(Bell::class, Bell::class);

    expect(app(Bell::class)->ring())->toBe('dong dong');
});

it('extends what the container makes', function () {
    app()->extend(Clapper::class, fn (Clapper $clapper, $app) => new Clapper($clapper->hit().'!'));

    expect(app(Clapper::class)->hit())->toBe('dong!')
        ->and(app(Bell::class)->ring())->toBe('dong! dong!');
});

it('makes another each time, or keeps the one that it made', function () {
    app()->bind(Clapper::class, SoftClapper::class);
    $clapper = app(Clapper::class);
    $clapper->sound = 'bang';
    expect(app(Clapper::class)->sound)->toBe('dong');

    app()->singleton(Clapper::class);
    $clapper = app(Clapper::class);
    $clapper->sound = 'bang';
    expect(app(Clapper::class)->sound)->toBe('bang')
        ->and(app(Bell::class)->ring())->toBe('bang bang');

    app()->extend(Clapper::class, fn (Clapper $clapper) => new Clapper($clapper->sound.'?'));
    $clapper = app(Clapper::class);
    $clapper->sound .= '!';
    expect(app(Clapper::class)->sound)->toBe('bang?!');
});

it('extends each one that it makes', function () {
    app()->extend(Clapper::class, fn (Clapper $clapper) => new Clapper($clapper->sound.'?'));
    app()->extend(Clapper::class, fn (Clapper $clapper) => new Clapper($clapper->sound.'!'));
    $clapper = app(Clapper::class);
    $clapper->sound = 'bang';

    expect(app(Clapper::class)->sound)->toBe('dong?!');
});

it('forgets an object that the test put there', function () {
    app()->instance(Clapper::class, new Clapper('clang'));
    expect(app(Clapper::class)->hit())->toBe('clang');
    app()->forgetInstance(Clapper::class);

    expect(app(Clapper::class)->hit())->toBe('dong');
});

it('makes a class again after it forgets the object', function () {
    app()->bind(Clapper::class, SoftClapper::class);
    app()->instance(Clapper::class, new Clapper('clang'));
    app()->forgetInstance(Clapper::class);

    expect(app(Clapper::class)->hit())->toBe('ding');
});

it('forgets a service that nobody asked for yet', function () {
    app()->forgetInstance(Greeter::class);

    $this->getJson('/api/accounts')->assertOk();
});

it('gives the services of Laravel by their interfaces and their names', function () {
    $hash = resolve(Hasher::class)->make('secret');
    resolve(CacheRepository::class)->put('bell', 'rang', 60);

    expect(Hash::check('secret', $hash))->toBeTrue()
        ->and(app('hash')->check('other', $hash))->toBeFalse()
        ->and(Cache::get('bell'))->toBe('rang')
        ->and(app('cache')->pull('bell'))->toBe('rang')
        ->and(app(Encrypter::class)->decrypt(app('encrypter')->encrypt(['a' => 1])))->toBe(['a' => 1])
        ->and(app(ConfigRepository::class)->get('auth.defaults.guard'))->toBe('web')
        ->and(app(UrlGenerator::class)->to('/bell'))->toBe(url('/bell'))
        ->and(app(ValidationFactory::class)->make(['a' => 1], ['a' => 'required'])->passes())->toBeTrue()
        ->and(app('translator')->get('auth.failed'))->toBe(__('auth.failed'));
});
