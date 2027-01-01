<?php
// Closures that the application keeps, which PHP calls while the browser waits, and values that only PHP knows. All pass.
use App\Models\Order;
use Illuminate\Support\Facades\{DB, Event, Http, Mail};

it('changes a binding of the application', function () {
    $name = 'Lamp shop';
    app()->bind('shop.title', fn () => $name);
    visit('/bound')->assertSee('Lamp shop')->assertDontSee('No title');
});
it('counts in a listener what the page did', function () {
    $seen = 0;
    Event::listen('shop.seen', function (string $path) use (&$seen): void {
        if ($path === 'bound') ++$seen;
    });
    $page = visit('/bound');
    $page->assertSee('No title');
    expect($seen)->toBe(1);
    $page->refresh()->assertSee('No title');
    expect($seen)->toBe(2);
});
it('changes each row that is made', function () {
    Order::creating(function (Order $order): void {
        $order->name = strtoupper($order->name);
    });
    $page = visit('/wizard/3');
    $this->completeWizard($page, 'Chair', 3);
    $page->assertSeeIn('#name', 'CHAIR');
    Order::flushEventListeners();
});
it('answers the requests of the application', function () {
    Http::fake(fn ($request) => Http::response(str_contains($request->url(), 'price') ? '42' : 'nothing'));
    visit('/price')->assertSeeIn('#price', '42');
    Http::assertSent(fn ($request) => $request->url() === 'http://prices.invalid/price');
});
it('knows what mail the page sent', function () {
    Mail::fake();
    visit('/orders')->assertSee('Orders');
    Mail::assertNothingSent();
});
it('compares with values of PHP', function () {
    $orders = collect(['Lamp', 'Chair'])->map(fn (string $name) => $this->order($name));
    $page = visit('/orders');
    $page->assertCount('ul > li', $orders->count())->assertSeeIn('#row-'.$orders[1]->id, $orders[1]->name)
        ->assertAttribute("#row-{$orders[0]->id}", 'id', "row-{$orders[0]->id}")->assertPathContains(trim('/orders', '/'))
        ->assertSourceHas("row-{$orders[0]->id}")->assertUrlIs(url('/orders'))->assertSeeIn('#total', DB::table('orders')->count());
    $page->navigate('/wizard/1')->fill('value', $orders[0]->name)->assertValue('value', $orders[0]->name);
});
it('opens a page in each turn of a loop', function () {
    foreach (['/orders' => 'Orders', '/' => 'Portal'] as $path => $title) {
        $page = visit($path);
        $page->assertSee($title)->assertPathIs($path);
        visit('/visits')->assertSee('New browser');
    }
});
it('reads what PHP says before the page opens', function () {
    $page = visit('/orders');
    if ($this->order('Lamp')->exists) {
        $page->assertSee('Lamp');
    }
});
it('opens the page only when something looks at it', function () {
    $seen = 0;
    Event::listen('shop.seen', function (string $path) use (&$seen): void {
        ++$seen;
    });
    $page = visit('/bound');
    $isThere = Order::query()->where('name', 'Nobody')->exists() && $page->script('1') === 1;
    if ($isThere) {
        $page->assertSee('Nobody');
    }
    foreach (Order::query()->where('name', 'Nobody')->get() as $order) {
        $page->assertSee($order->name);
    }
    expect($isThere)->toBeFalse()->and($seen)->toBe(0);
    $page->assertSee('No title');
    expect($seen)->toBe(1);
});
it('opens the page after what the same run did', function () {
    $page = visit('/orders');
    if (Order::query()->where('name', 'Nobody')->exists()) {
        $page->assertSee('Nobody');
    } else {
        $this->order('Chair');
        $page->assertSee('Chair');
    }
});
it('opens the page in the condition that is reached', function () {
    $page = visit('/orders');
    if (Order::query()->where('name', 'Nobody')->exists()) {
        $this->order('Lamp');
    } elseif ($page->script('1') === 1) {
        $this->order('Chair');
    }
    $page->assertDontSee('Chair');
    expect(Order::query()->where('name', 'Chair')->exists())->toBeTrue();
});
it('uses the methods that Laravel keeps for the test case', function () {
    $this->withoutExceptionHandling();
    $this->mock(ArrayObject::class, function ($mock): void {
        $mock->shouldReceive('count')->once()->andReturn(3);
    });
    visit('/bound')->assertSee('No title');
    expect(app(ArrayObject::class)->count())->toBe(3);
});
// Stays in PHP: nothing looks at the first page, and only some runs open the second.
it('leaves a page unopened before a block that opens another', function () {
    $seen = 0;
    Event::listen('shop.seen', function (string $path) use (&$seen): void {
        ++$seen;
    });
    visit('/bound');
    if (config('app.name') !== '') {
        visit('/orders')->assertSee('Orders');
    }
    expect($seen)->toBe(0);
});
