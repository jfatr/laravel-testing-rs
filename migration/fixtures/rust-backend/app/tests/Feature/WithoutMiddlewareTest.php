<?php

// Requests without some of their middleware, and routes of the test with one.
use App\Http\Middleware\CloseAtNight;
use App\Http\Middleware\CountVisits;
use App\Models\User;
use Illuminate\Auth\Middleware\Authenticate;
use Illuminate\Http\Request;
use Illuminate\Routing\Middleware\SubstituteBindings;
use Illuminate\Support\Facades\Route;

it('asks a route without any middleware', function () {
    $this->withoutMiddleware();

    $this->getJson('/api/open/team?team=red')->assertOk()->assertJson(['team' => 'red']);
    $this->getJson('/api/open/limited')->assertOk();
});

it('leaves out one that the route has not', function () {
    $this->withoutMiddleware([Authenticate::class, CountVisits::class]);

    $this->getJson('/api/open/team?team=%20red')->assertJson(['team' => 'red']);
});

it('leaves out one of the application that the project knows how to', function () {
    $this->withoutMiddleware(CloseAtNight::class);

    $this->getJson('/api/open/night')->assertOk();
});

it('puts back what it left out', function () {
    $this->withoutMiddleware()->withMiddleware();
    $this->withoutMiddleware(CountVisits::class)->withMiddleware(CountVisits::class);

    $this->getJson('/api/open/counted')->assertOk();
    $this->getJson('/api/open/me')->assertUnauthorized();
});

it('gives a middleware of Laravel to a route of its own', function () {
    Route::get('/own/one', fn () => ['one' => 1])->middleware('api');
    Route::middleware(['web'])->get('/own/two', fn (Request $request) => ['two' => $request->query('two')]);
    Route::middleware(SubstituteBindings::class)->group(function () {
        Route::post('/own/three', fn () => response()->json(['three' => 3], 201));
    });

    $this->getJson('/own/one')->assertOk()->assertExactJson(['one' => 1]);
    $this->getJson('/own/two?two=2')->assertExactJson(['two' => '2']);
    $this->postJson('/own/three')->assertCreated();
});

it('gives one to a route of its own for who is signed in', function () {
    Route::get('/own/four', fn () => ['four' => 4])->middleware('auth');
    $this->actingAs(User::factory()->create());

    $this->getJson('/own/four')->assertOk();
});
