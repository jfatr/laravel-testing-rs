<?php
declare(strict_types=1);

namespace Tests\Support;

// It needs the page of Playwright, which only PHP has.
final class Recorder
{
    public static function starts(object $page): void
    {
        $page->page()->context()->addInitScript('window.recorded = true');
    }
}
