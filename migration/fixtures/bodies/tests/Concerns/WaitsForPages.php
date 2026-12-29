<?php
declare(strict_types=1);

namespace Tests\Concerns;

use RuntimeException;
use Tests\Support\Recorder;

// Waits that ask PHP or the page until one of them is right, and a recorder that only some runs turn on.
trait WaitsForPages
{
    private ?\ArrayObject $notes = null;

    protected function notes(): void
    {
        $this->notes = new \ArrayObject;
    }

    protected function noted(object $page): string
    {
        $title = (string) $page->script('document.querySelector("h1").textContent');
        $this->notes->append($title);

        return $title.': '.$this->notes->count();
    }

    protected function waitsUntil(object $page, callable $isReady, float $seconds = 1.0): int
    {
        $deadline = microtime(true) + $seconds;
        $turns = 0;
        do {
            $turns++;
            if ($isReady() === true) {
                return $turns;
            }

            $page->wait(0.05);
        } while (microtime(true) < $deadline);

        throw new RuntimeException("not ready after {$turns} turns");
    }

    protected function waitsForText(object $page, string $text): void
    {
        $deadline = microtime(true) + 1;
        while (microtime(true) < $deadline) {
            if ($page->script('document.body.innerText.includes('.json_encode($text).')')) {
                return;
            }

            $page->wait(0.05);
        }

        throw new RuntimeException("never saw [$text]");
    }

    protected function textOf(object $page, string $selector): string
    {
        return (string) $page->script('document.querySelector('.json_encode($selector).').textContent');
    }

    protected function records(object $page): void
    {
        if (getenv('RECORDS_PAGES') !== '1') {
            return;
        }

        Recorder::starts($page);
    }
}
