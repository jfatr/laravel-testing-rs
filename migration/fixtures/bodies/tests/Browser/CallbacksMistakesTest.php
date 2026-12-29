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
