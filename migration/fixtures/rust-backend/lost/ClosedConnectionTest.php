<?php

use App\Models\User;

function closeConnection(): void {}

it('finds no rows after the server closed its connection', function () {
    User::factory()->create();
    closeConnection();
    $this->assertDatabaseCount('users', 0);
});
