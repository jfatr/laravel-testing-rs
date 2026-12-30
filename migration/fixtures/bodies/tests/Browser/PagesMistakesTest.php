<?php
// Each of them has to fail, in Pest and in Rust.
use PHPUnit\Framework\ExpectationFailedException;

it('looks in the first page for what the second one has', function () {
    $orders = visit('/orders');
    $first = visit('/first');
    $first->assertPathIs('/first');
    $orders->assertPathIs('/first');
});
it('expects a check to fail that passes', function () {
    $page = visit('/orders');
    expect(fn () => $page->assertNoJavaScriptErrors())->toThrow(ExpectationFailedException::class);
});
it('expects another text of the failure', function () {
    $page = visit('/first')->navigate('/orders');
    $page->script('window.dispatchEvent(new ErrorEvent("error", { message: "one" }))');
    expect(fn () => $page->assertNoJavaScriptErrors())->toThrow(ExpectationFailedException::class, 'two of them');
});
it('has an error in the script before the document', function () {
    $page = visit('/first');
    $page->page()->context()->addInitScript('window.dispatchEvent(new ErrorEvent("error", { message: "early" }))');
    $page->navigate('/orders')->assertNoJavaScriptErrors();
});
it('remembers the errors of the document before', function () {
    $page = visit('/first')->navigate('/orders');
    $page->script('setTimeout(() => { throw new Error("old") }); true');
    $page->assertSee('Orders')->navigate('/first')->assertNoJavaScriptErrors();
});
