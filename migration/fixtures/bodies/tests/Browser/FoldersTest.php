<?php
// The hooks that Pest.php gives to a folder run here too, in the order of Pest. All of them pass.
beforeEach(function () {
    config(['shop.hooks' => [...config('shop.hooks'), 'file']]);
});
afterEach(function () {
    expect(config('shop.hooks'))->toBe(['folder of portal.localhost', 'file', 'test', 'folder left']);
});

it('runs the hooks of its folder', function () {
    visit('/orders')->assertSee('Orders');
    expect(config('shop.hooks'))->toBe(['folder of portal.localhost', 'file']);
    config(['shop.hooks' => [...config('shop.hooks'), 'test']]);
});
// Stays in PHP: a method that calls itself.
it('runs them with its page in PHP', function () {
    $page = visit('/orders');
    $this->countDown($page, 1);
    config(['shop.hooks' => [...config('shop.hooks'), 'test']]);
});
