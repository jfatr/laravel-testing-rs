<?php

use Tests\BrowserCase;

require_once __DIR__.'/bootstrap.php';

pest()->extend(BrowserCase::class)->in('Browser');

const CURRENCY = 'EUR';

if (! function_exists('priceWithCurrency')) {
    function priceWithCurrency(int $price): string
    {
        return $price.' '.CURRENCY;
    }
}

// The hooks of a folder, which run before the ones of the file and as its test case.
pest()
    ->beforeEach(function (): void {
        config(['shop.hooks' => ['folder of '.$this->portal()]]);
    })
    ->afterEach(fn () => config(['shop.hooks' => [...config('shop.hooks'), 'folder left']]))
    ->in(__DIR__.'/Browser/FoldersTest.php', 'Browser/FoldersMistakesTest.php');

uses()->afterEach(function (): void {
    expect(config('shop.hooks'))->toBe([]);
})->in('Browser/FoldersMistakesTest.php');
