<?php
declare(strict_types=1);

namespace Tests\Concerns;

use App\Models\Order;

trait CompletesWizards
{
    private const LAST = 3;
    private const HELP = '#help';

    // Three levels, a parameter without a type, a default, and the page back.
    protected function completeWizard($page, string $name = 'Lamp', int $from = 1)
    {
        for ($step = $from; $step <= self::LAST; ++$step) $this->nextStep($page,$step===self::LAST ? $name : "value $step",$step);
        return $page->assertSee(static::WAIT);
    }

    private function nextStep(object $page, string $value, int $step): void
    {
        $this->seesStep($page,$step);
        $page->fill('value',$value)->press('Next');
    }

    protected function seesStep(object $page, int $step): void
    {
        $page->assertPathIs('/wizard/'.$step)->assertSee("Step $step");
    }

    // It ends before its checks when there is nothing to check.
    protected function seesName(object $page, ?string $name = null): void
    {
        if ($name === null) return;
        $page->assertSeeIn('#name','Order')->assertSee($name);
    }

    protected function askHelp($page, bool $ask)
    {
        if (! $ask) {
            return $page;
        }
        $page->click(self::HELP);

        return $page->assertSee('Ask us');
    }

    protected function seesRows($page, array $names, ?callable $after = null): void
    {
        foreach ($names as $name) {
            if ($name === '') continue;
            $page->assertSee($name);
        }
        if ($after) {
            $after($page);
        }
    }

    // It leaves from the middle of a loop.
    protected function seesUntil($page, string ...$names): int
    {
        foreach ($names as $at => $name) {
            if ($name === 'stop') {
                return $at;
            }
            $page->assertSee($name);
        }

        return -1;
    }

    protected function lastOrder($page): Order
    {
        $page->assertSee('Order sent');
        return Order::query()->latest('id')->firstOrFail();
    }

    // It calls itself, which has no Rust of its own.
    protected function countDown($page, int $times): void
    {
        $page->assertSee('Orders');
        if ($times > 0) $this->countDown($page,$times - 1);
    }

    // The test says what to do in some steps, by the name or by the kind of each.
    protected function walks($page, array $steps, array $handlers = []): array
    {
        $walked = [];
        foreach ($steps as $step) {
            $name = $step['name'];
            $kind = $step['kind'] ?? '';
            $handler = $handlers[$name] ?? $handlers[$kind] ?? null;
            if ($handler !== null) {
                $handler($page, $name);
            } else {
                $page->assertSee('Orders');
            }
            $walked[] = $handler === null ? "$name alone" : $name;
        }

        return $walked;
    }

    // Two keys for a field that only the caller knows.
    protected function rewrites($page, string $field, string $value): void
    {
        $page->keys($field,['End','Backspace']);
        $page->assertValue($field,$value);
    }

    protected function total($page): string
    {
        return $page->text('#total');
    }
}
