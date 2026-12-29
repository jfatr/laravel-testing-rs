<?php
// The portal and the hosts of the tenants. All of them pass.
it('opens the portal', function () {
    visit($this->portalUrl())->assertSee('Portal')->assertSeeIn('#host', 'portal.localhost')->assertPathIs('/')->assertHostIs('portal.localhost');
});
it('opens each tenant at its host', function () {
    $ana = $this->tenant('ana', 'Ana');
    $luis = $this->tenant('luis', 'Luis');
    $this->order('Lamp', $ana);
    $this->order('Chair', $luis);
    $page = visit($this->tenantUrl($ana));
    $page->assertSee('Shop Ana')->assertSee('Lamp')->assertDontSee('Chair');
    $page->navigate($this->tenantUrl($luis))->assertSee('Shop Luis')->assertSee('Chair')->assertDontSee('Lamp');
});
it('has a value in the path', function () {
    $ana = $this->tenant('ana', 'Ana');
    $order = $this->order('Lamp', $ana);
    $page = visit($this->tenantUrl($ana, '/orders/'.$order->id));
    $page->assertSee('Ana: Lamp')->assertPathIs('/orders/'.$order->id);
    $page->navigate($this->tenantUrl($ana)."orders/{$order->id}")->assertSee('Ana: Lamp');
});
it('has the links of its own host', function () {
    $page = visit($this->tenantUrl($this->tenant('ana', 'Ana')));
    $page->click('About')->assertSee('About Ana')->assertPathIs('/about');
});
it('goes from a tenant to a path of the server', function () {
    $page = visit($this->tenantUrl($this->tenant('ana', 'Ana')));
    $page->assertSee('Shop Ana');
    $page->navigate('/')->assertSee('Portal')->assertSeeIn('#host', '127.0.0.1');
});
it('second visit of another tenant', function () {
    $first = visit($this->tenantUrl($this->tenant('ana', 'Ana')));
    $first->assertSee('Shop Ana');
    $second = visit($this->tenantUrl($this->tenant('luis', 'Luis')));
    $second->assertSee('Shop Luis');
});
it('signs in at the frontend, which is another server', function () {
    $page = visit($this->frontendUrl('/start'))->assertSee('Front /start')->assertSeeIn('#member', 'nobody');
    $this->signInThroughFrontend($page, $this->member('ana@example.test'));
    $page->navigate($this->frontendUrl('/orders'))->assertPathIs('/orders')->assertSee('Front /orders')->assertSeeIn('#member', 'ana@example.test');
    $page->navigate('/orders')->assertSeeIn('#total', '0')->assertDontSee('Front');
});
