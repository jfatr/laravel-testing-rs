<?php

namespace App\Data;

use Spatie\LaravelData\Data;

/** A spot whose array has other names. */
class Spot extends Data
{
    public function __construct(public string $name, public ?Place $place = null) {}

    public static function fromArray(array $row): static
    {
        return new static($row['title'] ?? 'none', isset($row['at']) ? Place::from($row['at']) : null);
    }

    public static function fromNumber(int $number): self
    {
        return self::from(['title' => "spot $number"]);
    }
}
