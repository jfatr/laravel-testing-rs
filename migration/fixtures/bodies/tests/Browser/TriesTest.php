<?php
declare(strict_types=1);

uses(Tests\Concerns\TriesPages::class);

it('gives what a try and its catch return', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($this->reaches($page, 'Orders'))->toBeTrue()->and($this->reaches($page, 'Lamp'))->toBeFalse();
    $page->assertSee('Orders');
});
it('leaves a loop from a try', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($this->triesUntil($page, 'Third turn'))->toBe(3);
    $page->assertSee('Third turn');
});
it('goes on in a loop without a condition', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($this->insists($page, 'h1'))->toBe(1)->and($this->insists($page, '#late'))->toBe(2);
    $page->assertSee('Late');
});
it('keeps what a try assigns', function () {
    $page = visit('/second')->assertSee('Second');
    expect($this->headings($page, ['First']))->toBe(['First', 'Second']);
    $page->navigate('/orders');
    expect($this->headings($page, ['First']))->toBe(['First']);
});
it('takes a check of the page', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($this->refuses($page, '/orders'))->toBe('there')->and($this->refuses($page, '/second'))->toBe('refused');
});
it('runs what comes after a try', function () {
    $page = visit('/orders')->assertSee('Orders');
    $this->leavesMark($page, 'Orders');
    $page->assertTitle('left');
    expect($this->givesAfterMark($page))->toBe('0');
    $page->assertTitle('read');
});
it('gives an exception to the try of the test', function () {
    $page = visit('/orders')->assertSee('Orders');
    $said = 'nothing';
    try {
        $this->takesLogic($page, 'Lamp');
    } catch (RuntimeException $exception) {
        $said = $exception->getMessage();
    }
    expect($said)->toBe('never saw [Lamp]');
    $page->assertTitle('');
});
it('goes on with the next one from a catch', function () {
    $page = visit('/orders')->assertSee('Orders');
    expect($this->firstOf($page, 'Lamp', 'Orders', 'Chair'))->toBe('Orders');
    $page->assertTitle('..');
    expect($this->firstOf($page, 'Lamp', 'Chair'))->toBeNull();
    $page->assertTitle('....');
});
it('expects what a method throws in the place of a check', function () {
    $page = visit('/orders');
    expect(fn () => $this->mustBeAt($page, '/nowhere'))->toThrow(LogicException::class, 'the order is not at [/nowhere]');
    $page->assertSee('Orders');
});
