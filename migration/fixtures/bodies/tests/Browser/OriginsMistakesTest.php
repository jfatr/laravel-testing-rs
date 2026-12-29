<?php
// Each of them has to fail, in Pest and in Rust.
it('expects the rows of another tenant', function () {
    $ana = $this->tenant('ana', 'Ana');
    $luis = $this->tenant('luis', 'Luis');
    $this->order('Lamp', $ana);
    visit($this->tenantUrl($luis))->assertSee('Shop Luis')->assertSee('Lamp');
});
it('expects the name of another tenant', function () {
    $this->tenant('ana', 'Ana');
    visit($this->tenantUrl($this->tenant('luis', 'Luis')))->assertSee('Shop Ana');
});
it('takes a tenant for the portal', function () {
    visit($this->tenantUrl($this->tenant('ana', 'Ana')))->assertSee('Portal');
});
it('opens the order of another tenant', function () {
    $ana = $this->tenant('ana', 'Ana');
    $order = $this->order('Chair', $this->tenant('luis', 'Luis'));
    visit($this->tenantUrl($ana, '/orders/'.$order->id))->assertSee('Chair');
});
it('goes to a host that is not of the project', function () {
    visit('http://portal.invalid/')->assertDontSee('Nothing says this');
});
it('goes to a port where nobody answers', function () {
    visit('http://portal.localhost:9/')->assertDontSee('Nothing says this');
});
it('goes from a tenant to a path of the server and expects the tenant', function () {
    $page = visit($this->tenantUrl($this->tenant('ana', 'Ana')));
    $page->assertSee('Shop Ana');
    $page->navigate('/')->assertSee('Shop Ana');
});
it('expects the application at the frontend', function () {
    visit($this->frontendUrl('/orders'))->assertSeeIn('#total', '0');
});
it('expects another user at the frontend', function () {
    $page = visit($this->frontendUrl('/start'));
    $this->signInThroughFrontend($page, $this->member('ana@example.test'));
    $page->navigate($this->frontendUrl('/start'))->assertSeeIn('#member', 'luis@example.test');
});
