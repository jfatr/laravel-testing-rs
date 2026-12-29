<?php
// Each of them has to fail, in Pest and in Rust.
use Tests\Support\OrderCard;

it('has a broken check in the closure of a class', function () {
    $page = visit('/orders');
    OrderCard::shows('Lamp')->call($this, $page);
});
it('ends early and the test looks for more', function () {
    OrderCard::maybe(false)->call($this);
    visit('/orders')->assertSee('Lamp');
});
it('looks for a row that is not there', function () {
    $page = visit('/orders');
    $row = fn ($page) => $page->assertVisible('#row-1');
    $row($page);
});
it('looks in a callback for what is not there', function () {
    $this->order('Lamp');
    $page = visit('/orders');
    $this->seesRows($page, ['Lamp'], fn ($orders) => $orders->assertVisible('#row-99'));
});
it('looks for each of the names', function () {
    $this->order('Lamp');
    $page = visit('/orders');
    collect(['Lamp', 'Chair'])->each(fn (string $name) => $page->assertSee($name));
});
it('keeps the value that a closure took and misses it', function () {
    $name = 'Nobody has this';
    $this->order('Lamp');
    $page = visit('/orders');
    $look = fn () => $page->assertSee($name);
    $name = 'Lamp';
    $look();
});
it('never runs the closure that would fail, and fails later', function () {
    $page = visit('/orders');
    $look = fn () => $page->assertSee('Nobody has this');
    $page->assertSee('Lamp');
});
it('counts another number of rows', function () {
    OrderCard::check()->call($this);
    OrderCard::counts(2)->call($this);
});
it('expects another row by another name of the test', function () {
    $test = $this;
    $page = visit('/orders')->assertSee('Orders');
    $sees = function ($page) use ($test) {
        $test->seesRows($page, ['Lamp']);
    };
    $sees($page);
});
it('expects another text in the closure of a key', function () {
    $page = visit('/orders')->assertSee('Orders');
    $this->walks($page, [['name' => 'first'], ['name' => 'last']], ['last' => function ($page) {
        $page->assertSee('Lamp');
    }]);
});
