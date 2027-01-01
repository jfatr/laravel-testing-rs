<?php
declare(strict_types=1);

// Each of them has to fail, in Pest and in Rust.
uses(Tests\Concerns\TriesPages::class);

it('expects a text that never comes', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    expect($this->reaches($page, 'Lamp'))->toBeTrue();
});
it('ends a loop with its last failure', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->insists($page, '#never');
});
it('fails after what always runs', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->leavesMark($page, 'Lamp');
});
it('does not take the exception of another class', function () {
    $page = visit('/orders');
    $page->assertSee('Orders');
    $this->takesLogic($page, 'Lamp');
});
it('expects another path', function () {
    expect($this->refuses(visit('/orders'), '/second'))->toBe('there');
});
it('expects another class than what a method throws in the place of a check', function () {
    $page = visit('/orders');
    expect(fn () => $this->mustBeAt($page, '/nowhere'))->toThrow(DomainException::class);
});
