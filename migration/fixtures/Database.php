<?php
declare(strict_types=1);

use App\Account;

beforeEach(function (): void {
    $this->user = Account::factory()->create(['name'=>'Alice']);
    $this->actingAs($this->user);
});

it('reloads a model and checks the response', function (): void {
    $this->expectsDatabaseQueryCount(4);
    $this->user->update(['name'=>'Bob']);
    $this->getJson('/me')->assertOk()->assertJsonPath('name','Bob');
    test()->expectsDatabaseQueryCount(2,'default');
    expect(Account::query()->count())->toBe(1);
    $model = $this->user::class;
    expect($model::query()->first()->name)->toBe('Bob');
});

it('starts with an isolated account', function (): void {
    expect($this->user->fresh()->name)->toBe('Alice');
    $verb = 'get';
    $this->{$verb.'Json'}('/other')->assertNotFound();
    $state = 'renamed';
    expect(Account::factory()->count(1)->{$state}()->create()->first()->name)->toBe('Changed');
});

it('checks model keys and an explicit connection', function (): void {
    $this->assertDatabaseCount(Account::class,1);
    $this->assertDatabaseHas('accounts',['name'=>'Alice'],'default');
    $this->assertDatabaseMissing($this->user,['name'=>'Bob']);
    $this->assertModelExists($this->user);
    $this->assertNotSoftDeleted('accounts',['name'=>'Alice']);
    Account::query()->update(['deleted_at'=>'2025-01-01 00:00:00']);
    $this->assertSoftDeleted('accounts',['name'=>'Alice']);
    $this->user->delete();
    $this->assertModelMissing($this->user);
    $this->assertDatabaseEmpty('accounts');
});
