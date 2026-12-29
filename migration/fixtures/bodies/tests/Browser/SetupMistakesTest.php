<?php
// Each of them has to fail, in Pest and in Rust.
use App\Models\Order;

it('creates the second row that it does not need', function () {
    $this->order('Lamp');
    Order::query()->exists() || $this->order('Chair');
    visit('/orders')->assertSee('Lamp')->assertSee('Chair');
});
it('creates nothing', function () {
    Order::query()->exists() && $this->order('Lamp');
    visit('/orders')->assertSee('Lamp');
});
it('opens the path of another row', function () {
    $this->order('Lamp');
    $order = $this->order('Chair');
    visit('/orders/'.$order->id)->assertSee('Lamp');
});
it('expects the path of another row', function () {
    $order = $this->order('Lamp');
    visit("/orders/{$order->id}")->assertPathIs('/orders/'.($order->id + 1));
});
