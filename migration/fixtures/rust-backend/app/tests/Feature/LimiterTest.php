<?php

use Illuminate\Cache\RateLimiting\Limit;
use Illuminate\Routing\Middleware\ThrottleRequests;
use Illuminate\Support\Facades\RateLimiter;

beforeEach(function () {
    RateLimiter::for('api', fn () => Limit::none());
});

it('asks without a limit', function () {
    foreach (range(1, 3) as $time) {
        $this->getJson('/api/accounts')->assertOk()->assertHeaderMissing('X-RateLimit-Limit');
    }
});

it('has a middleware again', function () {
    $this->withoutMiddleware(ThrottleRequests::class)->withMiddleware([ThrottleRequests::class]);

    $this->withMiddleware()->getJson('/api/accounts')->assertOk();
});
