<?php
// Each of them has to fail, in Pest and in Rust.
use App\Models\Order;
use Tests\Support\OrderCount;
use Tests\Support\PlacesPage;

function missingWaiter(object $page): Closure
{
    return fn (string $selector): bool => (bool) $page->script('document.querySelector('.json_encode($selector).') !== null');
}

// On Playwright only.
it('waits for an element that is not there', function () {
    (new PlacesPage(visit('/orders')->assertSee('Orders')))->placeOf('#nobody');
});
it('reads the row of nobody', function () {
    expect((new PlacesPage(visit('/orders')))->firstRow())->toBe('Lamp');
});
it('looks for a number that no row has', function () {
    (new PlacesPage(visit('/orders')->assertSee('Orders')))->rowNumber('h1');
});
it('counts one order more', function () {
    $this->order('Lamp');
    visit('/orders')->assertSee('Lamp');
    (new OrderCount)->assertIs(2);
});
it('asks to a closure for a row of nobody', function () {
    $page = visit('/orders')->assertSee('Orders');
    $has = missingWaiter($page);
    expect($has('#row-0'))->toBeTrue();
});
it('runs the entry of a loop that fails', function () {
    $page = visit('/orders')->assertSee('Orders');
    $handlers = [];
    foreach (['first', 'second'] as $type) {
        $handlers[$type] = fn ($page) => $page->assertSee('Nobody');
    }
    $this->walks($page, [['name' => 'second']], $handlers + ['second' => fn ($page) => $page->assertSee('Orders')]);
});
it('is at the path that it left out', function () {
    $page = visit('/orders');
    $page->assertPathIsNot('/'.Order::query()->newModelInstance()->getTable());
});
it('expects an exception that nobody throws', function () {
    $page = visit('/first');
    $ana = $this->member('ana@example.test');
    expect(fn () => $this->sendSignIn($page, $ana))->toThrow(RuntimeException::class);
});
it('expects another text of an exception', function () {
    $page = visit('/first');
    $this->enterShop($page, 'ana@example.test');
    $eva = $this->member('eva@example.test');
    expect(fn () => $this->sendSignIn($page, $eva))->toThrow(RuntimeException::class, 'the shop is closed');
});
