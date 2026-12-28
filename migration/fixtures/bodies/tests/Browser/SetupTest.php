<?php
// Paths with a value and setup with a short circuit. All of them pass.
use App\Models\Order;

it('creates a row only when there is none', function () {
    Order::query()->exists() || $this->order('Lamp');
    Order::query()->exists() || $this->order('Chair');
    Order::query()->where('name', 'Lamp')->exists() && $this->order('Table');
    visit('/orders')->assertSee('Lamp')->assertSee('Table')->assertDontSee('Chair')->assertSeeIn('#total', '2');
});
it('opens the path of a row', function () {
    $order = $this->order('Lamp');
    $page = visit('/orders/'.$order->id);
    $page->assertSee('Lamp')->assertPathIs("/orders/{$order->id}");
    $next = $this->order('Chair');
    $page->navigate("/orders/{$next->id}")->assertSee('Chair')->assertPathIs('/orders/'.$next->id);
});
it('computes the path with a function', function () {
    $order = $this->order('Lamp');
    $path = sprintf('/orders/%d', $order->id);
    visit($path.'?from=list')->assertSee('Lamp')->assertPathIs($path);
});
it('creates with or', function () {
    Order::query()->first() or $this->order('Lamp');
    visit('/orders')->assertSee('Lamp');
});
