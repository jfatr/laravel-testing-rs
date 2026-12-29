<?php
// Each of them has to fail, in Pest and in Rust.
use App\Models\Order;
use Illuminate\Support\Facades\{Event, Http, Mail};

it('expects another binding', function () {
    app()->bind('shop.title', fn () => 'Lamp shop');
    visit('/bound')->assertSee('Chair shop');
});
it('expects the listener to run without a page', function () {
    $seen = 0;
    Event::listen('shop.seen', function () use (&$seen): void { ++$seen; });
    visit('/bound');
    expect($seen)->toBe(1);
});
it('expects another count of a listener', function () {
    $seen = 0;
    Event::listen('shop.seen', function () use (&$seen): void { ++$seen; });
    visit('/bound')->assertSee('No title');
    expect($seen)->toBe(2);
});
it('expects a request that nobody made', function () {
    Http::fake(fn ($request) => Http::response('42'));
    visit('/price')->assertSeeIn('#price', '42');
    Http::assertSent(fn ($request) => $request->url() === 'http://prices.invalid/other');
});
it('expects mail that nobody sent', function () {
    Mail::fake();
    visit('/orders')->assertSee('Orders');
    Mail::assertSent(\Illuminate\Mail\Mailable::class);
});
it('expects another number of rows', function () {
    $orders = collect([$this->order('Lamp')]);
    visit('/orders')->assertCount('ul > li', $orders->count() + 1);
});
it('expects the text of another row', function () {
    [$lamp, $chair] = [$this->order('Lamp'), $this->order('Chair')];
    visit('/orders')->assertSeeIn("#row-{$lamp->id}", $chair->name);
});
it('expects another URL', function () {
    visit('/orders')->assertUrlIs(url('/order'));
});
it('expects nothing to be null', function () {
    $order = $this->order('Lamp');
    visit('/orders')->assertSeeIn('#total', $order->tenant_id);
});
it('fails in the second turn of a loop', function () {
    foreach (['/orders', '/'] as $path) visit($path)->assertSee('Orders');
});
it('expects the same browser in each turn', function () {
    foreach ([1, 2] as $turn) {
        $page = visit('/visits');
        $turn === 1 ? $page->assertSee('New browser') : $page->assertSee('Known browser');
    }
});
it('checks each row', function () {
    $this->order('Lamp');
    visit('/orders')->assertSee('Lamp');
    Order::all()->each(fn (Order $order) => expect($order->tenant_id)->not->toBeNull());
});
it('stops at an error of the application', function () {
    $this->withoutExceptionHandling();
    Event::listen('shop.seen', function (): void { throw new RuntimeException('broken'); });
    visit('/bound')->assertDontSee('No title');
});
it('expects a call that nobody made', function () {
    $this->mock(ArrayObject::class, function ($mock): void { $mock->shouldReceive('count')->once(); });
    visit('/bound')->assertSee('No title');
});
