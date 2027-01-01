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

it('hears and counts the queries of another connection, and logs those of its own', function () {
    config(['database.connections.archive' => config('database.connections.pgsql')]);
    $heard = [];
    DB::listen(function ($query) use (&$heard) {
        $heard[] = [$query->connectionName, str_contains($query->sql, 'archived_accounts')];
    });
    DB::enableQueryLog();
    $this->expectsDatabaseQueryCount(1);

    $this->postJson('/api/accounts/archive')->assertOk()->assertJsonPath('count', 0);

    expect($heard)->toBe([['archive', true]])
        ->and(DB::getQueryLog())->toBe([]);
});

it('undoes a transaction whose last query a listener refuses', function () {
    $this->postJson('/api/accounts/invite')->assertOk()->assertJsonPath('count', 1);
    User::query()->delete();
    DB::listen(function ($query) {
        if (str_starts_with($query->sql, 'insert into "users"')) {
            throw new RuntimeException('refused');
        }
    });

    $this->postJson('/api/accounts/invite')->assertStatus(500);

    expect(User::query()->count())->toBe(0);
});
