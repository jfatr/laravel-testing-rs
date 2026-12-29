<?php
beforeEach(function () {
    $this->page = visit('/orders');
    if (config('shop.domain') === 'none') {
        $this->order('Lamp');
    }
});
afterEach(function () {
    $this->noteOrders(1);
});

it('ends with a check that fails', function () {
    $this->page->assertSee('Orders');
});
it('expects another page of the hook', function () {
    $this->seesRows($this->page, ['Lamp']);
});
