<?php
declare(strict_types=1);

namespace Tests\Support;

use Pest\Browser\Api\AwaitableWebpage;
use Pest\Browser\Api\PendingAwaitablePage;
use RuntimeException;

// What the screens of the shop share.
abstract class ShopPage
{
    protected const string LIST = 'ul';

    public function __construct(protected readonly PendingAwaitablePage|AwaitableWebpage $page, protected string $heading = 'Orders') {}

    abstract protected function path(): string;

    public function open(): static
    {
        $this->page->navigate($this->path());

        return $this->waitUntilVisible('h1');
    }

    public function heading(): string
    {
        return $this->page->text('body > h1');
    }

    public function assertHeading(): static
    {
        expect($this->heading())->toBe($this->heading);

        return $this;
    }

    protected function waitUntilVisible(string $selector, float $seconds = 5.0): static
    {
        $deadline = microtime(true) + $seconds;
        while (microtime(true) < $deadline) {
            if ($this->isVisible($selector)) {
                return $this;
            }
            $this->page->wait(0.02);
        }
        throw new RuntimeException("$selector never came");
    }

    protected function isVisible(string $selector): bool
    {
        return $this->page->page()->locator($selector)->first()->isVisible();
    }

    protected static function row(string $name): string
    {
        return self::LIST.' >> li:has-text("'.$name.'")';
    }
}
