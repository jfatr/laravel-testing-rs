<?php
declare(strict_types=1);

use Illuminate\Support\Facades\Event;
use Tests\Support\{ChildPage, ParentPage};

uses(Tests\Concerns\OpensShop::class);

it('waits for the end of a computed path', function () {
    $expected = sprintf('/wizard/%s', '*');
    visit('/wizard/1')->assertPathIs($expected);
});
it('looks at the beginning and the end of a path', function () {
    $prefix = trim(' /ord ');
    visit('/orders')->assertPathBeginsWith($prefix)->assertPathEndsWith('ers');
});
it('runs the last script of a method', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->saves($page);
    $page->assertScript('Boolean(window.saved)', true);
});
it('opens the page of a child class', function () {
    ChildPage::open()->assertSee('Second');
});
it('opens the page of its parent', function () {
    ParentPage::open()->assertSee('First');
});
it('writes a parameter in a loop', function () {
    $page = visit('/orders');
    $this->maybeMissing($page, null, 'Orders');
});
// Stays in PHP: Rust opens a page where it is read.
it('gives two pages to a method', function () {
    $this->checkBoth(visit('/second'), visit('/second'));
});
// Stays in PHP: the method writes a private property.
it('keeps a private value of the test case', function () {
    $page = visit('/orders');
    $this->openOnce($page);
    $this->openOnce($page);
    expect($this->seenTimes())->toBe('xx');
});
// Stays in PHP: the page is a value of the ternary.
it('chooses a page', function () {
    $many = $this->title() === 'Orders';
    $page = $many ? $this->openOrders() : $this->openOrders();
    $page->assertSee('Orders');
});
it('gives an argument by its name', function () {
    $this->order(name: 'Lamp');
    visit('/orders')->assertSee('Lamp');
});
it('calls a private method of a trait', function () {
    $page = visit('/orders');
    $this->openShop($page);
});
it('calls a method with an attribute', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->noteOrders(0);
});
it('signs in through another method', function () {
    $page = visit('/');
    $this->openAs($page);
    $page->assertSee('Hello member@example.test');
});
