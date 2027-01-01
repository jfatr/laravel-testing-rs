<?php

use App\Models\User;

// One at a time, in the order of their names and in the same database.
function closeConnection(): void {}

it('a case fails after the server closed its connection', function () {
    User::factory()->create();
    closeConnection();
    $this->assertDatabaseCount('users', 7);
});

it('begins the next one with a connection of its own', function () {
    User::factory()->create();
    $this->assertDatabaseCount('users', 1);
});

it('skips itself', function () {
    $isOffline = true;
    if ($isOffline) {
        $this->markTestSkipped('offline');
    }

    expect(1)->toBe(2);
});
