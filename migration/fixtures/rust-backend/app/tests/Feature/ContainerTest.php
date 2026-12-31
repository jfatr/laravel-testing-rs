<?php

use App\Models\Owner;
use App\Models\Shelf;
use App\Observers\OwnerObserver;
use App\Services\Greeter;
use App\Services\OwnerNames;
use App\Services\ShelfNames;
use App\Services\ShelfOwners;
use Illuminate\Foundation\Testing\RefreshDatabase;

// What the container gives to an observer.
uses(RefreshDatabase::class);

it('gives the service of the application', function () {
    expect(Owner::create(['name' => '@x'])->name)->toBe('plain @x');
});

it('gives the double of the test', function () {
    $this->mock(OwnerNames::class)->shouldReceive('named')->once()->with('@x')->andReturn('double');

    expect(Owner::create(['name' => '@x'])->name)->toBe('double');
});

it('gives a spy', function () {
    $this->spy(OwnerNames::class)->shouldReceive('named')->andReturn('spied');

    expect(Owner::create(['name' => '@x'])->name)->toBe('spied');
});

it('gives a double in the place of one with services, or of a service of it', function () {
    $this->mock(ShelfOwners::class)->shouldReceive('of')->andReturn('somebody');
    expect(Shelf::create(['name' => 'the @'])->name)->toBe('the somebody');

    $this->mock(ShelfNames::class)->shouldReceive('named')->andReturn('double');
    expect(Shelf::create(['name' => 'the @'])->name)->toBe('double');
});

it('gives the class that a provider binds, or the double of the first', function () {
    expect(Owner::create(['name' => '!x'])->name)->toBe('HI !x');

    $this->mock(Greeter::class)->shouldReceive('greet')->andReturn('hello');
    expect(Owner::create(['name' => '!x'])->name)->toBe('hello');
});

it('gives a double of the observer', function () {
    $this->mock(OwnerObserver::class, function ($mock) {
        $mock->shouldReceive('saving')->once();
        $mock->shouldReceive('creating')->once();
    });

    expect(Owner::create(['name' => '@x'])->name)->toBe('@x');
});
