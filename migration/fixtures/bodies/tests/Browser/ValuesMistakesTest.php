<?php
declare(strict_types=1);

use Illuminate\Support\Facades\Event;
use Tests\Support\ChildPage;

uses(Tests\Concerns\OpensShop::class);

it('expects a visit that nothing looks at', function () {
    $seen = 0;
    Event::listen('shop.seen', function () use (&$seen): void { ++$seen; });
    visit('/bound');
    visit('/orders')->assertSee('Orders');
    expect($seen)->toBe(1);
});
it('takes the query for a part of a computed path', function () {
    $expected = sprintf('/orders?from=%s', 'list');
    visit('/orders?from=list')->assertPathIs($expected);
});
it('takes the query for a part of the path', function () {
    visit('/orders?from=list')->assertPathIs('/orders?from=list');
});
it('looks for an empty beginning', function () {
    $prefix = trim(' ');
    visit('/orders')->assertPathBeginsWith($prefix);
});
it('looks for an empty end', function () {
    $suffix = trim(' ');
    visit('/orders')->assertPathEndsWith($suffix);
});
it('looks for an empty beginning of the fragment', function () {
    $prefix = trim(' ');
    visit('/orders#a')->assertFragmentBeginsWith($prefix);
});
it('forgets the last script of a method', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->saves($page);
    $page->assertScript('Boolean(window.saved)', false);
});
it('takes the page of a child class for that of its parent', function () {
    ChildPage::open()->assertSee('First');
});
it('takes a parameter that a loop writes for null', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->maybeMissing($page);
});
// Stays in PHP: Rust opens a page where it is read.
it('gives another first page to a method', function () {
    $this->checkBoth(visit('/first'), visit('/second'));
});
// Stays in PHP: the method writes a private property.
it('loses a private value of the test case', function () {
    $page = visit('/orders');
    $this->openOnce($page);
    expect($this->seenTimes())->toBe('never');
});
it('gives an argument to another name', function () {
    $this->order(name: 'Lamp');
    visit('/orders')->assertSee('Desk');
});
// Stays in PHP: the closure looks at a page that its argument leaves.
it('checks the page of a closure and that of its argument', function () {
    $page = visit('/first');
    $check = function ($other) use ($page) {
        $page->assertSee('Second');
        $other->assertSee('Second');
    };
    $check(visit('/second'));
});
// Stays in PHP: the text of a page that a method gives.
it('reads what is not there for nobody', function () {
    $this->openOrders()->text('#absent');
});
