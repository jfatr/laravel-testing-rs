<?php

namespace App\Support;

/** A sum that keeps its lines, of which its JSON says nothing. */
class Total implements \JsonSerializable
{
    private array $lines = [];

    private float $sum = 0;

    public function add(string $name, float $amount): static
    {
        $this->lines[$name] = $amount;
        $this->sum += $amount;

        return $this;
    }

    public function sum(): float
    {
        return round($this->sum, 2);
    }

    public function jsonSerialize(): array
    {
        return ['sum' => $this->sum, 'lines' => count($this->lines), 'rest' => new Blank];
    }
}
