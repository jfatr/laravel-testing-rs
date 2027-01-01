<?php

use App\Enums\Plan;

// Data sets that PHP computes: the rows come from it.
function probe_rows(): array
{
    return array_map(fn (int $n): array => [$n, str_repeat('long text ', $n), ['n' => $n, 'plans' => [Plan::Team], 'half' => $n / 2, 'none' => null]], range(1, 12));
}

it('computed rows', function (int $n, string $text, array $more) {
    expect(strlen($text))->toBe(10 * $n)->and($more['n'])->toBe($n)->and($more['plans'])->toBe([Plan::Team])->and($more['half'])->toEqual($n / 2)->and($more['none'])->toBeNull();
})->with(probe_rows());

it('computed by name', function (Plan $plan, float $half, string $bytes) {
    expect($plan->value)->toBe('team')->and($half)->toBe(0.1)->and(bin2hex($bytes))->toBe('ff00');
})->with(fn () => array_map(fn ($n) => ['bytes' => "\xff\0", 'half' => 0.1, 'plan' => Plan::Team], ['one of a long name that says more' => 1, 'b' => 2]));
