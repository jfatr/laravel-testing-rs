<?php
// The same callbacks with another expectation. All fail.
use App\Models\Order;
use Illuminate\Support\Facades\Http;

function callbacksMistake(string $name): Order
{
    return Order::query()->create(['name' => $name]);
}

it('expects another text of an item', function () {
    collect(['Lamp', 'Chair'])->each(fn (string $name) => callbacksMistake($name));
    $page = visit('/orders')->assertSee('Orders');
    expect(collect(range(1, 2))->map(fn (int $row): string => $this->textOf($page, "ul > li:nth-child($row)"))->all())->toBe(['Lamp', 'Lamp']);
});
it('waits for a request that nobody makes', function () {
    Http::fake();
    $page = visit('/orders')->assertSee('Orders');
    $this->waitsUntil($page, function (): bool {
        try {
            Http::assertSentCount(1);

            return true;
        } catch (Throwable) {
            return false;
        }
    });
});
it('waits for a text that the page does not have', function () {
    $page = visit('/orders');
    $this->waitsForText($page, 'Nobody has this');
});
it('reads the page before a callback changes it, and expects what it has later', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($page->text('#total').collect([1])->map(function () use ($page): string {
        callbacksMistake('Chair');
        $page->navigate('/orders');

        return $this->textOf($page, '#total');
    })->implode(','))->toBe('11');
});
// Stays in PHP: another table in a branch that does not run.
it('misses the text of the closures of the branch that ran', function () {
    $page = visit('/orders')->assertSee('Orders');
    $handlers = ['a' => fn ($page) => $page->assertSee('Nobody has this')];
    if (getenv('NOBODY_SETS_THIS')) {
        $handlers = ['a' => fn ($page) => $page->assertSee('Orders')];
    }
    $this->walks($page, [['name' => 'a']], $handlers);
});
// Stays in PHP: the closure is of one table or of the other.
it('misses the text of the closure of the first table', function () {
    $page = visit('/orders')->assertSee('Orders');
    $this->runsEither($page, 'a', ['a' => fn ($page) => $page->assertSee('Nobody has this')], ['a' => fn ($page) => $page->assertSee('Orders')]);
});
// Stays in PHP: is_callable() of a closure that Rust has.
it('misses the text of a closure that something asks whether it is one', function () {
    $page = visit('/orders')->assertSee('Orders');
    $this->runsCallable($page, 'a', ['a' => fn ($page) => $page->assertSee('Nobody has this')]);
});
