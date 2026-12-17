<?php
declare(strict_types=1);

$shared = new stdClass;
$shared->page = null;

it('captures a browser page', function () use ($shared): void {
    $shared->page = visit('/')->page();
    expect($shared->page->url())->toContain('/');
});

it('rejects navigation on the previous page', function () use ($shared): void {
    expect($shared->page)->not->toBeNull('missing previous page');
    $usable = true;
    try {
        $shared->page->goto('about:blank');
    } catch (Throwable $failure) {
        $usable = false;
    }
    visit('/');
    expect($usable)->toBeFalse('previous page accepted navigation');
});
