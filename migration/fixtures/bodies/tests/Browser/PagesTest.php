<?php
// Two pages in one test, and what a page tells of its errors. All of them pass.
use Pest\Browser\Api\AwaitableWebpage;
use PHPUnit\Framework\ExpectationFailedException;

it('goes back to the first page after another one opened', function () {
    $this->order('Lamp');
    $orders = visit('/orders')->assertSee('Lamp');
    $first = visit('/first')->assertPathIs('/first');
    $orders->assertPathIs('/orders')->assertSee('Lamp');
    $first->assertPathIs('/first');
    $orders->refresh()->assertSee('Lamp');
});
it('gives each page to a method', function () {
    $this->order('Lamp');
    $orders = visit('/orders');
    $this->seesTitle($orders);
    $other = visit('/first');
    $this->order('Chair');
    $orders->refresh();
    $this->seesTitle($orders)->assertSee('Chair');
    $other->assertPathIs('/first');
});
it('expects a check of the page to fail', function (string $message) {
    $page = visit('/first')->navigate('/orders');
    assert($page instanceof AwaitableWebpage);
    $page->script('window.dispatchEvent(new ErrorEvent("error", { message: '.json_encode($message).' }))');
    expect(fn () => $page->assertNoJavaScriptErrors())->toThrow(ExpectationFailedException::class, $message);
})->with(['TypeError: it broke', 'Another one']);
// And 1 rows more.
it('runs a script before each document', function () {
    $page = visit('/first');
    $page->page()->context()->addInitScript('window.early = document.readyState');
    $page->navigate('/orders')->assertScript('window.early', 'loading');
});
