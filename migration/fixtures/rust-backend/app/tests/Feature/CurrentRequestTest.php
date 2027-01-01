<?php

// What a test reads and writes in the request of the console, in other guards and in a view.
use App\Models\User;
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Auth;

it('writes in the request that there is before any other', function () {
    request()->merge(['team' => 'red', 'seats' => ['free' => 2]]);
    request()->mergeIfMissing(['team' => 'blue', 'size' => 3]);

    expect(request('team'))->toBe('red')
        ->and(request('seats.free'))->toBe(2)
        ->and(request()->input('size'))->toBe(3)
        ->and(request('none', 'nothing'))->toBe('nothing')
        ->and(request('none', fn () => 'made'))->toBe('made')
        ->and(request()->all())->toBe(['team' => 'red', 'seats' => ['free' => 2], 'size' => 3])
        ->and(request()->method())->toBe('GET')
        ->and(request(['size']))->toBe(['size' => 3]);
    expect(request()->replace(['a' => 1])->all())->toBe(['a' => 1]);
});

it('sends a request that has nothing of it', function () {
    request()->merge(['team' => 'red']);

    $this->getJson('/api/open/team')->assertExactJson(['team' => null]);
});

it('writes in the body of a request that it made', function () {
    $request = Request::create('/teams?page=2', 'POST', ['team' => 'red']);
    $request->merge(['team' => 'blue', 'size' => 3]);

    expect($request->all())->toBe(['team' => 'blue', 'size' => 3, 'page' => '2'])
        ->and($request->query('team'))->toBeNull();
});

it('tells who is signed in with another guard', function () {
    $user = User::factory()->create();
    expect(Auth::guard('external')->check())->toBeFalse()
        ->and(Auth::guard('external')->user())->toBeNull();

    Auth::guard('external')->login($user);
    expect(Auth::guard('external')->id())->toBe($user->id)
        ->and(auth('external')->user()->is($user))->toBeTrue()
        ->and(Auth::check())->toBeFalse();

    Auth::guard('external')->logout();
    expect(Auth::guard('external')->guest())->toBeTrue();
});

it('signs in with a guard that the project knows', function () {
    $user = User::factory()->create();
    Auth::guard('keys')->setUser($user);
    expect(Auth::guard('keys')->user()->name)->toBe($user->name);

    $this->getJson('/api/open/team')->assertOk();
});

it('renders a view', function () {
    $html = view('accounts.card', ['name' => 'Ann <3', 'seats' => ['free' => 2]])->with('links', ['one', 'two'])->render();

    expect($html)->toContain('<p>Ann &lt;3 has 2 seats</p>')->toContain('<a>two</a>')->not->toContain('<a>three</a>');
});
