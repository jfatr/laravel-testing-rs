<?php
// Methods of the test case, of its trait and of its parent that take the page. All of them pass.
it('gives the page to a method of three levels', function () {
    $page = visit('/wizard/1');
    $this->completeWizard($page);
    $page->assertPathIs('/sent')->assertSeeIn('#name', 'Lamp');
});
it('names an argument and keeps the page that comes back', function () {
    $page = visit('/wizard/2');
    $sent = $this->completeWizard($page, from: 2, name: 'Order of Ana');
    $sent->assertPathIs('/sent');
    $this->seesName($sent, 'Order of Ana');
    $this->assertOrders(1);
});
it('goes on from the page that a method gives', function () {
    $this->completeWizard(visit('/wizard/3'), 'Chair', 3)->assertSeeIn('#name', 'Chair')->assertPathIs('/sent');
});
it('ends early and goes on', function () {
    $page = visit('/wizard/1');
    $this->askHelp($page, false)->assertDontSee('Ask us');
    $page = $this->askHelp($page, true);
    $page->assertSee('Ask us');
});
it('changes only its own variables', function () {
    $name = 'Table';
    $page = visit('/wizard/3');
    $this->completeWizard($page, 'Chair', 3);
    $order = $this->lastOrder($page);
    expect($order->name)->toBe('Chair')->and($name)->toBe('Table');
});
it('calls the method of the class and of its parent', function () {
    $this->seesTitle(visit('/orders'))->assertPathIs('/orders');
});
it('opens the page in a method', function () {
    $this->order('Lamp');
    $page = $this->openOrders();
    $page->assertSee('Lamp');
    expect($this->total($page))->toBe('1');
    $this->seesRows($page, ['', 'Lamp']);
});
it('reads the page after what the test did before looking', function () {
    $page = visit('/orders');
    $this->order('Late');
    $this->seesRows($page, ['Late']);
});
it('leaves a method from the middle of a loop', function () {
    $this->order('Lamp');
    $page = visit('/orders');
    expect($this->seesUntil($page, 'Orders', 'Lamp', 'stop', 'Nobody has this'))->toBe(2);
});
it('has two names for a page', function () {
    $page = visit('/wizard/3');
    $same = $page;
    $same->fill('value', 'Chair');
    $page = $page->press('Next');
    $same->assertSee('Order sent');
    $page->assertSeeIn('#name', 'Chair');
});
// Stays in PHP: a method that calls itself.
it('calls itself', function () {
    $page = visit('/orders');
    $this->countDown($page, 2);
    $page->assertPathIs('/orders');
});
it('counts in a static property, which touches no page', function () {
    $page = visit('/orders');
    expect($this->timesCounted())->toBe($this->timesCounted() - 1);
    $page->assertSee('Orders');
});
it('gives two keys to a field that the test names', function () {
    $page = visit('/wizard/1')->fill('value', 'Lamps!');
    $this->rewrites($page, trim(' [name=value] '), 'Lamps');
});
it('calls a method that calls a function of Pest.php', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    expect($this->countedPrice())->toBe(App\Models\User::query()->count().' EUR');
});
it('runs a function of Pest.php that says where its file is', function () {
    visit('/orders')->assertSee('Orders');
    expect(array_unique($this->countedPlaces()))->toBe([base_path('tests')]);
});
