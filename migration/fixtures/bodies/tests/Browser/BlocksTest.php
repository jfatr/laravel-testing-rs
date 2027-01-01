<?php
// Steps of Playwright's own page inside of one block, closures that a function gives, and tables of them. All of them pass.
use App\Models\Order;
use Tests\Support\OrderCount;
use Tests\Support\PlacesPage;

beforeEach(function () {
    $this->look = fn (object $page, string $name): object => $page->assertSee($name);
});

function rowWaiter(object $page): Closure
{
    return function (string $selector) use ($page): bool {
        $literal = json_encode($selector, JSON_THROW_ON_ERROR);
        for ($times = 0; $times < 3; ++$times) {
            if ((bool) $page->script("document.querySelector({$literal}) !== null")) {
                return true;
            }
            $page->wait(0.01);
        }

        return false;
    };
}

function placesOf(string $name): array
{
    $order = Order::query()->create(['name' => $name]);
    $places = new PlacesPage(visit('/orders'));

    return [$order, $places];
}

function orderOnce(string $name): Order
{
    Order::query()->where('name', $name)->exists() || Order::query()->create(['name' => $name]);

    return Order::query()->where('name', $name)->sole();
}

// On Playwright only.
it('finds the place of an element that settled', function () {
    [$order, $places] = placesOf('Lamp');
    $place = $places->placeOf('#row-'.$order->id);
    expect($place)->toHaveKeys(['x', 'y', 'width', 'height'])
        ->and($places->tagAt($place))->toBe('LI')
        ->and($places->placeOfMissing())->toBeNull();
});
// On Playwright only.
it('takes the picture of an element', function () {
    [, $places] = placesOf('Lamp');
    expect(getimagesizefromstring($places->picture('body'))['mime'])->toBe('image/jpeg');
});
it('reads one of many elements or none', function () {
    $page = visit('/orders');
    $places = new PlacesPage($page);
    expect($places->firstRow())->toBeNull();
    $order = $this->order('Lamp');
    $this->order('Chair');
    $places->open();
    expect($places->firstRow())->toContain('Lamp')
        ->and($places->rowNumber('ul li'))->toBe($order->id);
});
it('waits with a closure of the object', function () {
    $places = new PlacesPage(visit('/orders'));
    expect($places->rows())->toBe(0);
    $places->add('Lamp');
    expect($places->waitForRows(0))->toBe(1);
});
it('fills by the page of what a method gives', function () {
    $page = visit('/wizard/2');
    (new PlacesPage($page))->writeAt('[name=value]', 'La')->writeByKeys('mñ');
    $page->assertValue('value', 'Lamñ');
});
it('follows many steps of one object', function () {
    $places = new PlacesPage(visit('/orders'));
    $places->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')
        ->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->at('h1')->add('Lamp')->open();
    expect($places->rows())->toBe(1);
});
it('keeps the closure that a function gives', function () {
    $order = $this->order('Lamp');
    $page = visit('/orders')->assertSee('Orders');
    $has = rowWaiter($page);
    expect($has("#row-{$order->id}"))->toBeTrue()
        ->and($has('#row-0'))->toBeFalse();
});
it('makes a table of closures in a loop', function () {
    $page = visit('/orders')->assertSee('Orders');
    $note = function ($page, string $name): void {
        $page->script('document.body.append('.json_encode("noted $name ").')');
    };
    $handlers = [];
    foreach (['first', 'second'] as $type) {
        $handlers[$type] = function ($page, string $name) use ($note): void {
            $note($page, $name);
        };
    }
    $steps = [['name' => 'first'], ['name' => 'last'], ['name' => 'nobody']];
    expect($this->walks($page, $steps, $handlers + [
        'last' => function ($page) {
            $page->assertSee('noted first');
        },
    ]))->toBe(['first', 'last', 'nobody alone']);
    expect($type)->toBe('second');
});
it('calls the closure of beforeEach', function () {
    $this->order('Lamp');
    $page = visit('/orders');
    ($this->look)($page, 'Lamp')->assertSee('Orders');
});
it('makes what nobody made', function () {
    $first = orderOnce('Lamp');
    expect(orderOnce('Lamp')->id)->toBe($first->id);
    visit('/orders')->assertSee('Lamp');
    (new OrderCount)->assertIs(1)->assertIs(1);
});
it('knows numbers and paths as it runs', function () {
    $second = $this->order('Lamp')->id;
    $this->order('Chair');
    $page = visit('/orders');
    $at = Order::query()->count() - 1;
    expect($page->page()->locator('ul li')->nth($at)->innerText())->toContain('Chair');
    $page->assertPathIsNot('/orders/'.$second);
});
it('expects the exception of a sign-in', function () {
    $page = visit('/first');
    $this->enterShop($page, 'ana@example.test');
    $eva = $this->member('eva@example.test');
    expect(fn () => $this->sendSignIn($page, $eva))->toThrow(RuntimeException::class, 'the shop answered');
});
it('takes the test case by another name', function () {
    $test = $this;
    $count = 0;
    $page = visit('/orders');
    $add = function (string $name) use ($test, $page): bool {
        $order = $test->order($name);
        $page->navigate('/orders')->assertSee($order->name);

        return $test instanceof PHPUnit\Framework\TestCase;
    };
    expect($add('Lamp'))->toBeTrue()->and($count)->toBe(0);
});
