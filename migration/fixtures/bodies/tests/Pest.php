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

const TESTS = __DIR__;

/** @return list<string> Where this file is, as each of these says it. */
function placesOfPest(string $of = __DIR__): array
{
    $class = new class
    {
        public string $of = __DIR__;
    };

    return [TESTS, $of, dirname(__FILE__), $class->of];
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
