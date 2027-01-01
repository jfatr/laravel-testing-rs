<?php

namespace App\Support;

class Till
{
    /** @param array<string, int> $coins */
    public function total(array $coins): int
    {
        return array_sum($coins);
    }

    /** @return array<string, int|null> */
    private function withEmpty(array $coins): array
    {
        return [...$coins, 'notes' => null];
    }
}
