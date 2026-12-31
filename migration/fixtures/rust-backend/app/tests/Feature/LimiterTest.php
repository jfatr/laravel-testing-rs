<?php

use Illuminate\Cache\RateLimiting\Limit;
use Illuminate\Support\Facades\RateLimiter;

beforeEach(function () {
    RateLimiter::for('api', fn () => Limit::none());
});

it('asks without a limit', function () {
    foreach (range(1, 3) as $time) {
        $this->getJson('/api/accounts')->assertOk()->assertHeaderMissing('X-RateLimit-Limit');
    }
});
