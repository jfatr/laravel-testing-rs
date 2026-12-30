<?php
declare(strict_types=1);

namespace Tests\Support;

use Pest\Browser\Api\AwaitableWebpage;
use Pest\Browser\Api\PendingAwaitablePage;

final class WizardPage extends ShopPage
{
    private int $step = 1;

    public function __construct(PendingAwaitablePage|AwaitableWebpage $page, string $heading = 'Orders')
    {
        parent::__construct($page, $heading);
    }

    public function open(): static
    {
        parent::open();

        return $this->waitUntilVisible('h1');
    }

    protected function path(): string
    {
        return "/wizard/$this->step";
    }

    public function from(int $step): self
    {
        $this->step = $step;

        return $this;
    }

    public function finish(string $name): self
    {
        $this->page->fill('value', $name)->press('Next')->assertPathIs('/sent');

        return $this;
    }

    public function sentName(): string
    {
        return $this->page->text('#name');
    }
}
