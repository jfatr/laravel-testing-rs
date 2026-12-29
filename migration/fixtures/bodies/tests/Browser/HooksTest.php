<?php
beforeEach(function () {
    $this->page = visit('/orders');
    if (config('shop.domain') === 'none') {
        $this->order('Lamp');
    }
});
afterEach(function () {
    $this->noteOrders(0);
});

it('looks at a page of the hook', function () {
    $this->page->assertSee('Orders');
});
it('gives a page of the hook to a method', function () {
    $this->seesRows($this->page, ['Orders']);
    $this->page->assertPathIs('/orders');
});
