<?php

use App\Models\User;
use Illuminate\Support\Facades\DB;
use Illuminate\Support\Facades\Notification;

it('logs the queries that the application makes, and no others', function () {
    DB::flushQueryLog();
    DB::enableQueryLog();

    expect(DB::getQueryLog())->toBe([]);

    $this->getJson('/api/accounts')->assertOk();
    $few = count(DB::getQueryLog());
    DB::disableQueryLog();
    User::factory()->count(5)->create();
    $this->getJson('/api/accounts')->assertOk();

    expect($few)->toBeGreaterThan(0)
        ->and(DB::getQueryLog())->toHaveCount($few);

    DB::flushQueryLog();
    DB::enableQueryLog();
    $this->getJson('/api/accounts')->assertOk()->assertJsonPath('count', 5);

    expect(count(DB::getQueryLog()))->toBeLessThanOrEqual($few);
});

it('logs what each query was given', function () {
    $heard = 0;
    DB::listen(function () use (&$heard) {
        $heard++;
    });
    DB::enableQueryLog();
    $this->postJson('/api/accounts', ['name' => 'Ada', 'email' => 'ada@example.org'])->assertCreated();
    $log = collect(DB::getQueryLog());

    expect($log)->toHaveCount($heard)
        ->and($log->contains(fn ($query) => str_starts_with($query['query'], 'insert into "users"')))->toBeTrue()
        ->and($log->contains(fn ($query) => str_contains(strtolower($query['query']), 'savepoint')))->toBeFalse()
        ->and($log->pluck('query')->every(fn ($sql) => is_string($sql)))->toBeTrue();

    Notification::fake();
    $user = User::sole();
    DB::flushQueryLog();
    $this->postJson("/api/accounts/{$user->id}/notify")->assertOk();
    $read = collect(DB::getQueryLog())->first(fn ($query) => count($query['bindings']) === 1);

    expect((int) $read['bindings'][0])->toBe($user->id);
});
