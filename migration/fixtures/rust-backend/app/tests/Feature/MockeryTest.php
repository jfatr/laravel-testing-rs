<?php

use App\Services\LoudGreeter;
use App\Services\Sealer;
use Mockery\MockInterface;

it('makes a double with what it answers', function () {
    $sealer = Mockery::mock(Sealer::class, ['seal' => 'a seal', 'weigh' => 3]);

    expect($sealer->seal('one'))->toBe('a seal')
        ->and($sealer->weigh())->toBe(3)
        ->and($sealer)->toBeInstanceOf(Sealer::class);

    $sealer->shouldReceive('seal')->with('two')->andReturn('another');
    expect($sealer->seal('two'))->toBe('another')
        ->and($sealer->weigh())->toBe(3);
});

it('makes a double of no class with what it answers', function () {
    $counter = Mockery::mock(['total' => 3, 'none' => null]);

    expect($counter->total())->toBe(3)
        ->and($counter->none())->toBeNull();
});

it('makes a double with answers and a function', function () {
    $sealer = Mockery::mock(Sealer::class, ['seal' => 'a seal'], function (MockInterface $mock): void {
        $mock->shouldReceive('weigh')->once()->andReturn(4);
    });

    expect($sealer->seal('one'))->toBe('a seal')
        ->and($sealer->weigh())->toBe(4);
});

it('makes a double with the arguments of the constructor', function () {
    $greeter = Mockery::mock(LoudGreeter::class, [])->makePartial();
    $greeter->shouldReceive('greet')->once()->with('Ada')->andReturn('quiet');

    expect($greeter->greet('Ada'))->toBe('quiet');
});
