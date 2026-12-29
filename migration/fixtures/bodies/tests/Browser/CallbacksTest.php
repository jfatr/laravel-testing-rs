<?php
// Callbacks that end with the step that takes them, and code that waits for something else than the page. All pass.
use App\Models\Order;
use Illuminate\Support\Facades\Http;

function callbacksOrder(string $name): Order
{
    return Order::query()->create(['name' => $name]);
}

function callbacksAwait(object $page, Order $order, string $name, float $seconds = 1.0): string
{
    $deadline = microtime(true) + $seconds;
    do {
        $found = (string) $order->newQuery()->whereKey($order->getKey())->value('name');
        if ($found === $name) {
            return $found;
        }

        $page->wait(0.05);
    } while (microtime(true) < $deadline);

    return $found;
}

it('reads the page for each item of a collection', function () {
    collect(['Lamp', 'Chair'])->each(fn (string $name) => callbacksOrder($name));
    $page = visit('/orders')->assertSee('Orders');
    $mark = '<';
    $texts = collect(['total' => '#total', 'last' => 'ul > li:last-child'])
        ->map(fn (string $selector, string $name): string => $name.$mark.$this->textOf($page, $selector))->implode('|');
    $mark = 'changed later';
    expect($texts)->toBe('total<2|last<Chair');
    $rows = collect(range(1, 2))->map(function (int $row) use ($page): ?string {
        if ($row === 2) {
            return null;
        }

        return $this->textOf($page, "ul > li:nth-child($row)");
    });
    expect($rows->all())->toBe(['Lamp', null]);
    expect(collect([])->map(fn ($selector) => $this->textOf($page, $selector))->count())->toBe(0);
});
it('waits until a check of PHP is right', function () {
    Http::fake(['*' => Http::response('42')]);
    $page = visit('/orders')->assertSee('Orders');
    $turns = $this->waitsUntil($page, function () use ($page): bool {
        try {
            Http::assertSentCount(1);

            return true;
        } catch (Throwable) {
            $page->navigate('/price');

            return false;
        }
    });
    expect($turns)->toBe(2);
    $page->assertSeeIn('#price', '42');
});
it('waits for something that no page shows', function () {
    $page = visit('/orders')->assertSee('Orders');
    Http::fake(['*' => Http::response('42')]);
    Http::get('http://prices.invalid/other');
    expect($this->waitsUntil($page, function (): bool {
        try {
            Http::assertSentCount(1);

            return true;
        } catch (Throwable) {
            return false;
        }
    }))->toBe(1);
});
it('waits as the first thing that it does with the page', function () {
    $page = visit('/orders');
    $this->waitsForText($page, 'Orders');
    expect($page->text('#total'))->toBe('0');
});
it('waits in a function of the file for as long as a value says', function () {
    $page = visit('/orders')->assertSee('Orders');
    $order = $this->order('Lamp');
    $order->name = 'Chair';
    $order->save();
    $page->wait($order->exists ? 0.01 : 60);
    expect(callbacksAwait($page, $order, 'Chair'))->toBe('Chair');
});
it('calls an object that the test case keeps', function () {
    $this->notes();
    $page = visit('/orders')->assertSee('Orders');
    expect($this->noted($page))->toBe('Orders: 1');
});
it('has a recorder that nobody turned on', function () {
    $page = visit('/orders');
    $this->records($page);
    $page->assertSee('Orders');
    $this->records($page);
});
it('reads the page before a callback changes it', function () {
    $page = visit('/orders')->assertSee('Orders');
    $moves = function () use ($page): string {
        callbacksOrder('Lamp');
        $page->navigate('/orders');

        return $this->textOf($page, '#total');
    };
    expect($page->text('#total').collect([1])->map(function () use ($page): string {
        callbacksOrder('Chair');
        $page->navigate('/orders');

        return $this->textOf($page, '#total');
    })->implode(','))->toBe('01');
    expect([$page->text('#total'), $moves(), $page->text('#total')])->toBe(['1', '2', '2']);
});
it('has a private property without a value yet', function () {
    $page = visit('/orders');
    expect($this->later($page))->toBe('none');
    expect($this->visits($page, 3))->toBe(3);
    // The file of its class has strict types.
    expect($this->visits($page, '5'))->toBe(-3);
});
// Stays in PHP: another table in a branch that does not run.
it('keeps the closures of the branch that ran', function () {
    $page = visit('/orders')->assertSee('Orders');
    $handlers = ['a' => fn ($page) => $page->assertSee('Orders')];
    if (getenv('NOBODY_SETS_THIS')) {
        $handlers = ['a' => fn ($page) => $page->assertSee('Nobody has this')];
    }
    $this->walks($page, [['name' => 'a']], $handlers);
});
// Stays in PHP: the closure is of one table or of the other.
it('takes the closure of the first table', function () {
    $page = visit('/orders')->assertSee('Orders');
    $this->runsEither($page, 'a', ['a' => fn ($page) => $page->assertSee('Orders')], ['a' => fn ($page) => $page->assertSee('Nobody has this')]);
});
