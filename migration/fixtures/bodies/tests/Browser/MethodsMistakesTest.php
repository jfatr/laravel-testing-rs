<?php
// Each of them has to fail, in Pest and in Rust.
it('has a broken check in the third level', function () {
    $page = visit('/wizard/2');
    $this->completeWizard($page);
});
it('has another name at the end', function () {
    $page = $this->completeWizard(visit('/wizard/3'), 'Chair', 3);
    $this->seesName($page, 'Order of Luis');
});
it('ends early before the check that the test needs', function () {
    $page = visit('/wizard/1');
    $this->askHelp($page, false);
    $page->assertVisible('#note');
});
it('ends early without any check', function () {
    $page = visit('/wizard/3');
    $this->seesName($page);
    $page->assertSee('Order sent');
});
it('counts what PHP checks', function () {
    $this->completeWizard(visit('/wizard/3'), 'Chair', 3);
    $this->assertOrders(2);
});
it('misses a row of a list', function () {
    $this->order('Lamp');
    $this->seesRows($this->openOrders(), ['Lamp', 'Chair']);
});
it('has another total', function () {
    $this->order('Lamp');
    expect($this->total(visit('/orders')))->toBe('2');
});
it('made the row before the page opened', function () {
    $page = visit('/orders');
    $this->order('Late');
    $page->assertSee('Orders')->assertDontSee('Late');
});
// Stays in PHP: a method that calls itself.
it('calls itself and fails', function () {
    $page = visit('/wizard/1');
    $this->countDown($page, 1);
    $page->assertPathIs('/wizard/1');
});
