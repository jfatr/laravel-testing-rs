<?php
declare(strict_types=1);

namespace Tests\Support;

use App\Models\Order;
use Closure;

// Checks that several tests share, as closures.
final class OrderCard
{
    private const TITLE = 'Orders';

    public static function check(): Closure
    {
        return function (): void {
            $order = $this->order('Lamp');
            $page = visit('/orders');
            $page->assertSee('Orders')->assertVisible('#row-'.$order->id);
        };
    }

    public static function shows(string $name, int $times = 1): Closure
    {
        return function (object $page) use ($name, $times): void {
            for ($i = 0; $i < $times; ++$i) $page->assertSee($name);
        };
    }

    public static function opens(): Closure
    {
        return static fn () => visit('/orders')->assertSee(self::TITLE)->assertPathIs('/orders');
    }

    public static function maybe(bool $looks): Closure
    {
        return function () use ($looks): void {
            $page = visit('/orders');
            if (! $looks) return;
            $page->assertSee('Lamp');
        };
    }

    public static function counts(int $count): Closure
    {
        return function () use ($count): void {
            expect(Order::query()->count())->toBe($count);
        };
    }
}
