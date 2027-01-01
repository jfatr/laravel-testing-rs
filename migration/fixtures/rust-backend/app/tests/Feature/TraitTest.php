<?php

use Database\Factories\Concerns\MakesCodes;

uses(MakesCodes::class);

it('has the methods of a trait that is out of tests/', function () {
    expect($this->makeCode())->toBe('AB-7')
        ->and(static::makeCode())->toBe('AB-7')
        ->and($this->codeFor('x'))->toBe('xxAB-7')
        ->and($this->codeFor('x', times: 1))->toBe('xAB-7');
});
