<?php
declare(strict_types=1);

use App\Account;

beforeEach(function (): void {
    $this->user = Account::factory()->create(['name'=>'Alice']);
    $this->actingAs($this->user);
});

it('reloads a model and checks the response', function (): void {
    $this->user->update(['name'=>'Bob']);
    $this->getJson('/me')->assertOk()->assertJsonPath('name','Bob');
    expect(Account::query()->count())->toBe(1);
});

it('starts with an isolated account', function (): void {
    expect($this->user->fresh()->name)->toBe('Alice');
    $this->getJson('/other')->assertNotFound();
});
