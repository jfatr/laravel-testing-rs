<?php

namespace App\Support;

class Till
{
    /** @return array<string, int|null> */
    private function withEmpty(array $coins): array
    {
        return [...$coins, 'notes' => null];
    }
}
