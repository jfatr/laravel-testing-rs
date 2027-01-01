<?php

namespace App\Support;

use App\Enums\Feature;

class Features
{
    /** @param list<Feature> $granted */
    private function __construct(private readonly array $granted) {}

    public static function for(?string $state): self
    {
        return new self($state === 'open' ? Feature::cases() : [Feature::Labels]);
    }

    public function allows(Feature $feature): bool
    {
        return in_array($feature, $this->granted, true);
    }
}
