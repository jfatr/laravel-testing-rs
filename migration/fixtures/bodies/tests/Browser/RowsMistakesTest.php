<?php

declare(strict_types=1);

// And 3 rows more.
it('expects the text of another row', function (string $path, string $text) {
    visit($path)->assertSee($text);
})->with([
    'orders' => ['/orders', 'Step 1'],
    'first step' => ['/wizard/1', 'Step 2'],
    'second step' => ['/wizard/2', 'Step 1'],
]);
it('expects the name of another row', function (string $name, string $other) {
    $page = visit('/wizard/3');
    $this->completeWizard($page, $name, 3);
    $page->assertPathIs('/sent')->assertSeeIn('#name', $other);
})->with([
    'desk' => ['Desk', 'Chair'],
    'chair' => ['Chair', 'Desk'],
]);
