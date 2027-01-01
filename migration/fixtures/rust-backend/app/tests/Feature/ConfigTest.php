<?php

// What the helper `config` of the project doesn't know, and what its application has no place for.
use Illuminate\Support\Facades\DB;

it('reads what the application in PHP has', function () {
    expect(config('auth.defaults.guard'))->toBe('web')
        ->and(config('auth.defaults.guard', 'other'))->toBe('web')
        ->and(config()->string('auth.defaults.guard'))->toBe('web');
});

it('gives the default of a key that nobody has', function () {
    expect(config('services.nowhere.key'))->toBeNull()
        ->and(config('services.nowhere.key', 'usual'))->toBe('usual')
        ->and(config('services.nowhere.key', fn () => 'made'))->toBe('made');
});

it('changes what each request reads again', function () {
    config(['app.name' => 'Desk', 'session.lifetime' => 5]);

    $this->getJson('/api/name')->assertExactJson(['name' => 'Desk', 'minutes' => 5]);
});

it('sets what the application has already', function () {
    config(['auth.defaults.guard' => 'web']);

    $this->getJson('/api/accounts')->assertOk();
});

it('asks a connection at another address', function () {
    config(['database.connections.archive' => array_merge(config('database.connections.pgsql'), ['host' => 'localhost', 'password' => 'a secret/of @ this', 'sslmode' => 'prefer'])]);

    expect(DB::connection('archive')->scalar('select 1 + 1'))->toBe(2);
});

it('asks a connection to another database', function () {
    config(['database.connections.archive' => array_merge(config('database.connections.pgsql'), ['database' => 'postgres'])]);

    expect(DB::connection('archive')->scalar('select current_database()'))->toBe('postgres');
});
