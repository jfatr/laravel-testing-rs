<?php

declare(strict_types=1);

// The rows of a data set are the same test with other values, and each one has to get its own.
// And 5 rows more.
it('sees the page of its row', function (string $path, string $text, array $more) {
    $page = visit($path)->assertPathIs($path)->assertSee($text);
    $this->seesRows($page, $more);
    expect([$path, count($more)])->toBe([$path, $path === '/orders' ? 1 : 2]);
})->with([
    'orders' => ['/orders', 'Orders', ['Orders']],
    'first step' => ['/wizard/1', 'Step 1', ['Step', '1']],
    'second step' => ['/wizard/2', 'Step 2', ['2', 'Step 2']],
]);
it('fills the value of its row', function (?string $name, int $from) {
    $page = visit('/wizard/'.$from);
    $name === null ? $this->completeWizard($page, from: $from) : $this->completeWizard($page, $name, $from);
    $page->assertPathIs('/sent')->assertSeeIn('#name', $name ?? 'Lamp');
})->with([
    'quotes; let it = 1;' => ['A "quoted"; let name = 1;', 3],
    'two lines' => ['Desk \ 2', 2],
    'without a name' => [null, 3],
    'the same step' => ['Chair', 3],
]);
