<?php

use App\Models\User;
use Illuminate\Support\Facades\DB;

it('sees rows that PHP has not committed', function () {
    User::factory()->create(['email' => 'same@example.test', 'name' => 'First', 'email_verified_at' => null]);
    $this->assertDatabaseCount('users', 1);
    $this->assertDatabaseHas('users', ['email' => 'same@example.test', 'email_verified_at' => null]);
    $this->assertDatabaseMissing('users', ['name' => 'Second']);
    $this->assertDatabaseCount('users', 1, 'sqlite');
    $this->assertDatabaseCount('users as members', 1);
});

it('starts with its own rows', function () {
    $this->assertDatabaseCount('users', 0);
    DB::table('users')->insert(['email' => 'same@example.test', 'name' => 'Second', 'password' => 'secret']);
    $this->assertDatabaseHas('users', ['email' => 'same@example.test', 'name' => 'Second']);
});

it('takes a number for a column, as SQLite does', function () {
    $this->assertDatabaseMissing('users', [0 => 5]);
});

it('fails an incorrect SQLite count', function () {
    $this->assertDatabaseCount('users', 1);
});
