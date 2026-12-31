<?php

it('reads a configuration file with the environment of then', function () {
    putenv('SESSION_COOKIE=desk');
    $first = require config_path('session.php');
    putenv('SESSION_COOKIE=shop');
    $second = require config_path('session.php');
    putenv('SESSION_COOKIE');

    expect($first['cookie'])->toBe('desk');
    expect($second['cookie'])->toBe('shop');
});

it('goes on in an application made with another environment', function () {
    putenv('SESSION_COOKIE=desk');
    $this->refreshApplication();
    putenv('SESSION_COOKIE');

    expect(config('session.cookie'))->toBe('desk');
    $this->getJson('/api/accounts')->assertOk()->assertJsonPath('count', 0);
});

it('has the functions of an extension, and knows what can be called', function () {
    expect(function_exists('mb_strlen'))->toBeTrue();
    expect(fn () => 1)->toBeCallable();
    expect('no such function')->not->toBeCallable();
});
