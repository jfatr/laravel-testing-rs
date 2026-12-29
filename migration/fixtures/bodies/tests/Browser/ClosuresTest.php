<?php
// Checks inside of a closure, of the project or of the test. All of them pass.
use Tests\Support\OrderCard;

function seesRow(object $page, int $id): object
{
    return $page->assertVisible("#row-$id");
}

it('runs the closure of a class with the test', function () {
    OrderCard::check()->call($this);
});
it('runs the closure of a class', function () {
    (OrderCard::opens())();
});
it('gives values to the closure of a class', function () {
    $this->order('Lamp');
    $page = visit('/orders');
    OrderCard::shows('Lamp', times: 2)->call($this, $page);
    (OrderCard::shows('Orders'))($page);
    OrderCard::counts(1)->call($this);
});
it('looks in an arrow function', function () {
    $order = $this->order('Lamp');
    $page = visit('/orders');
    $row = fn ($page) => $page->assertVisible('#row-'.$order->id);
    $row($page);
});
it('looks in a callback of a method', function () {
    $this->order('Lamp');
    $id = $this->order('Chair')->id;
    $page = visit('/orders');
    $this->seesRows($page, ['Lamp'], fn ($orders) => $orders->assertVisible('#row-'.$id)->assertSee('Chair'));
});
it('looks in tap and in each', function () {
    $orders = collect([$this->order('Lamp'), $this->order('Chair')]);
    $page = visit('/orders');
    tap($page, function ($page) {
        $page->assertVisible('#total');
    });
    collect(['Lamp', 'Chair'])->each(fn (string $name) => $page->assertSee($name));
    expect($orders)->toHaveCount(2);
});
it('looks in a function of the file', function () {
    $order = $this->order('Lamp');
    $page = visit('/orders');
    seesRow($page, $order->id)->assertSee('Lamp');
});
it('keeps the value that a closure took', function () {
    $name = 'Lamp';
    $this->order('Lamp');
    $page = visit('/orders');
    $look = fn () => $page->assertSee($name);
    $name = 'Nobody has this';
    $look();
});
it('calls the test by another name in a closure', function () {
    $test = $this;
    $page = visit('/orders')->assertSee('Orders');
    $sees = function ($page) use ($test) {
        $test->seesRows($page, ['Orders']);
    };
    $sees($page);
    expect($test->total($page))->toBe('0');
});
it('chooses a closure by its key', function () {
    $page = visit('/orders')->assertSee('Orders');
    $notes = function ($page, string $name): void {
        $page->script('document.body.append('.json_encode("noted $name ").')');
    };
    $steps = [['name' => 'first'], ['name' => 'second', 'kind' => 'note'], ['name' => 'third', 'kind' => 'other'], ['name' => 'note', 'kind' => 'first']];
    expect($this->walks($page, $steps, [
        'first' => function ($page) {
            $page->assertDontSee('noted second')->assertDontSee('noted note');
        },
        'note' => $notes,
    ]))->toBe(['first', 'second', 'third alone', 'note']);
    $page->assertSee('noted second')->assertSee('noted note')->assertDontSee('noted first');
});
it('has no closure for some values', function () {
    $page = visit('/orders')->assertSee('Orders');
    [$one, $other] = [trim(' with one '), trim(' none ')];
    $handlers = ! str_starts_with($one, 'with') ? [] : ['step' => fn ($page) => $page->assertSeeIn('#total', '0')];
    $without = str_starts_with($other, 'with') ? ['step' => fn ($page) => $page->assertSee('Lamp')] : [];
    expect($this->walks($page, [['name' => 'step']], handlers: $handlers))->toBe(['step']);
    expect($this->walks($page, [['name' => 'step']], $without))->toBe(['step alone']);
    expect($this->walks($page, [['name' => 'step']]))->toBe(['step alone']);
});
