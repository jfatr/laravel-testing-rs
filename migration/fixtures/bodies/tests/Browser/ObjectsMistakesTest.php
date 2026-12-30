<?php
// Each of them has to fail, in Pest and in Rust.
use Tests\Support\OrdersPage;
use Tests\Support\WizardPage;

it('expects a row that nobody made', function () {
    $this->order('Lamp');
    (new OrdersPage(visit('/first')))->open()->assertRows(2);
});
it('expects the heading of another screen', function () {
    (new WizardPage(visit('/first'), 'Step 3'))->from(2)->open()->assertHeading();
});
it('expects the row by its name before the change', function () {
    $order = $this->order('Shelf');
    OrdersPage::rename($order, 'Desk');
    $orders = (new OrdersPage(visit('/first')))->open();
    expect($orders->heading())->toBe('Shelf');
});
it('expects the name that another wizard sent', function () {
    $wizard = (new OrdersPage(visit('/orders')))->startWizard(3)->finish('Desk');
    expect($wizard->sentName())->toBe('Lamp');
});
it('expects another user after the sign-in', function () {
    $page = visit('/first');
    $this->enterShop($page, 'ana@example.test');
    $page->navigate('/account')->assertSee('Hello luis@example.test');
});
it('signs in twice in the same document', function () {
    $page = visit('/first');
    $this->enterShop($page, 'ana@example.test');
    $this->enterShop($page, 'eva@example.test');
});
