<?php

use App\Support\Till;

it('has the keys of the array that a private method gives', function () {
    $till = new ReflectionClass(Till::class);
    $method = $till->getMethod('withEmpty');
    $method->setAccessible(true);

    $coins = $method->invoke($till->newInstanceWithoutConstructor(), ['cents' => 5]);

    expect($coins)->toHaveKey('notes')
        ->and($coins['notes'])->toBeNull()
        ->and($coins['cents'])->toBe(5);
});
