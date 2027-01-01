<?php

namespace App\Data;

use App\Models\Owner;
use Illuminate\Support\Collection;
use Spatie\LaravelData\Data;

/** A place that is made from more than its array. */
class Place extends Data
{
    public function __construct(public string $name, public int $floor = 0) {}

    public static function fromOwner(Owner $owner): self
    {
        return new self($owner->name, 3);
    }

    public static function fromText(string $text): self
    {
        [$name, $floor] = explode(':', $text);

        return new self($name, (int) $floor);
    }

    public static function fromMany(string $name, int $floor): self
    {
        return new self(strtoupper($name), $floor);
    }

    public static function fromList(Collection $names): self
    {
        return new self($names->implode('+'));
    }
}
