<?php
declare(strict_types=1);

namespace Tests\Concerns;

use LogicException;
use RuntimeException;

// What a project does when the page may not be ready: it tries again, or it goes on without it.
trait TriesPages
{
    private function waitsFor(object $page, string $text, int $times = 2): void
    {
        foreach (range(1, $times) as $time) {
            if ($page->script('document.body.innerText.includes('.json_encode($text).')')) return;
            usleep(1000);
        }

        throw new RuntimeException("never saw [$text]");
    }

    protected function reaches(object $page, string $text): bool
    {
        try {
            $this->waitsFor($page,$text);

            return true;
        } catch (RuntimeException) {
            return false;
        }
    }

    // The third turn is the one that finds it.
    protected function triesUntil(object $page, string $text): int
    {
        foreach (range(1, 3) as $attempt) {
            if ($attempt === 3) $page->script('document.body.append('.json_encode($text).')');

            try {
                $this->waitsFor($page,$text,1);

                return $attempt;
            } catch (RuntimeException) {
                // Again.
            }
        }

        throw new RuntimeException('no turn found it');
    }

    // The first text that the page has.
    protected function firstOf(object $page, string ...$texts): ?string
    {
        foreach ($texts as $text) {
            $page->script('document.title += "."');

            try {
                $this->waitsFor($page,$text,1);

                return $text;
            } catch (RuntimeException) {
                continue;
            }
        }

        return null;
    }

    // A loop without a condition: a failure that it knows is one more turn, and the last one is a failure.
    protected function insists(object $page, string $selector, int $last = 3): int
    {
        $turns = 0;
        for ($attempt = 1; ; $attempt++) {
            $turns++;
            try {
                if ($attempt === 2) $page->script('document.body.insertAdjacentHTML("beforeend","<i id=late>Late</i>")');
                $this->knows($page,$selector);
                break;
            } catch (\Throwable $exception) {
                if ($attempt >= $last || ! str_contains($exception->getMessage(),'not here')) {
                    throw $exception;
                }
                usleep(1000);
            }
        }

        return $turns;
    }

    private function knows(object $page, string $selector): void
    {
        if (! $page->script('document.querySelector('.json_encode($selector).') !== null')) throw new LogicException("$selector is not here");
    }

    protected function headings(object $page, array $known): array
    {
        try {
            $this->waitsFor($page,'Second');
            $found = ['Second'];
        } catch (RuntimeException) {
            return $known;
        }

        return [...$known, ...$found];
    }

    // A check of the page is a failure of PHPUnit, which is a RuntimeException.
    protected function refuses(object $page, string $path): string
    {
        try {
            $page->assertPathIs($path);
        } catch (LogicException) {
            return 'logic';
        } catch (RuntimeException $exception) {
            return $exception instanceof \PHPUnit\Framework\AssertionFailedError ? 'refused' : 'other';
        }

        return 'there';
    }

    // Who calls it hears of the order, and not of what the page lacks.
    protected function mustBeAt(object $page, string $path): void
    {
        try {
            $page->assertPathIs($path);
        } catch (RuntimeException) {
            throw new LogicException("the order is not at [$path]");
        }
    }

    protected function leavesMark(object $page, string $text): void
    {
        try {
            $this->waitsFor($page,$text);
        } finally {
            $page->script('document.title = "left"');
        }
    }

    protected function givesAfterMark(object $page): string
    {
        try {
            return $page->text('#total');
        } catch (RuntimeException) {
            return 'nothing';
        } finally {
            $page->script('document.title = "read"');
        }
    }

    // It takes only what it knows: the other goes on to the test.
    protected function takesLogic(object $page, string $text): string
    {
        try {
            $this->waitsFor($page,$text);
        } catch (LogicException) {
            return 'taken';
        }

        return 'seen';
    }
}
