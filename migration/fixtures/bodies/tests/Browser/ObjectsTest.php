<?php
// Classes of the project that keep the page. All of them pass.
use Tests\Support\OrdersPage;
use Tests\Support\WizardPage;

it('opens a screen by its object', function () {
    $this->order('Lamp');
    $page = visit('/first');
    (new OrdersPage($page))->open()->assertHeading()->assertListed('Lamp')->assertRows(1);
    $page->assertPathIs('/orders');
});
it('keeps the object and what it reads', function () {
    $orders = new OrdersPage(visit('/orders'));
    $orders->assertRows(0);
    $this->order('Chair');
    $this->order('Table');
    $orders->open()->assertListed('Chair', 'Table')->assertRows(2);
    expect($orders->heading())->toBe('Orders');
});
it('gives a value that only the test knows to the object', function () {
    $order = $this->order('Shelf');
    $name = 'Shelf of '.$order->id;
    OrdersPage::rename($order, $name);
    $page = visit('/first')->withTimezone('Europe/Madrid');
    (new OrdersPage($page))->open()->assertListed($name)->assertRows(1);
});
it('goes from one object to another', function () {
    $page = visit('/orders');
    $wizard = (new OrdersPage($page))->startWizard(3);
    $wizard->assertHeading()->finish('Desk');
    expect($wizard->sentName())->toBe('Desk');
    $this->assertOrders(1);
});
it('changes what the object keeps before it opens', function () {
    $wizard = (new WizardPage(visit('/first'), heading: 'Step 2'))->from(2);
    $wizard->open()->assertHeading();
});
it('signs in with the page of Playwright', function () {
    $page = visit('/first');
    $user = $this->enterShop($page, 'ana@example.test');
    $page->navigate('/account')->assertSee('Hello '.$user->email);
});
it('signs in before the object opens', function () {
    $page = visit('/login');
    $this->order('Rug');
    $this->enterShop($page, 'eva@example.test');
    (new OrdersPage($page))->open()->assertListed('Rug');
    $page->navigate('/account')->assertSee('Hello eva@example.test');
});
