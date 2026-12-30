<?php
declare(strict_types=1);

namespace Tests\Support;

use App\Models\Order;
use PHPUnit\Framework\Assert;

// An object of the project with checks of its own, which has no page.
final class OrderCount
{
    public function assertIs(int $count): self
    {
        Assert::assertSame($count, Order::query()->count());

        return $this;
    }
}
