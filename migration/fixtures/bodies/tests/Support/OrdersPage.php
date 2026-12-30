<?php
declare(strict_types=1);

namespace Tests\Support;

use App\Models\Order;

final class OrdersPage extends ShopPage
{
    private const string PATH = '/orders';

    // A constant made of others, which only this class can read.
    private const string ROWS = self::LIST.' li';

    protected function path(): string
    {
        return self::PATH;
    }

    public function assertListed(string ...$names): static
    {
        foreach ($names as $name) {
            $this->waitUntilVisible(self::row($name));
        }

        return $this;
    }

    public function assertRows(int $count): static
    {
        expect($this->page->page()->locator(self::ROWS)->count())->toBe($count);

        return $this;
    }

    // It gives another screen, over the same page.
    public function startWizard(int $step = 1): WizardPage
    {
        return (new WizardPage($this->page, "Step $step"))->from($step)->open();
    }

    // Nothing here has the page.
    public static function rename(Order $order, string $name): Order
    {
        test()->assertNotSame('', $name);
        $found = Order::query()->findOrFail($order->id);
        $found->fill(['name' => $name])->save();

        return $found;
    }
}
