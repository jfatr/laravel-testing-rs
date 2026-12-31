<?php

namespace App\Observers;

use App\Models\Shelf;
use App\Services\ShelfNames;

/** It writes the names without their last point, but for what is done with asWritten(), gives a number to `#` and an owner to `@`. */
class ShelfObserver
{
    private static int $standing = 0;

    public function __construct(private readonly ShelfNames $names) {}

    public static function asWritten(callable $work): mixed
    {
        self::$standing++;
        try {
            return $work();
        } finally {
            self::$standing--;
        }
    }

    public function saving(Shelf $shelf): void
    {
        if (! $this->standsDown()) {
            $shelf->name = rtrim($shelf->name, '.');
        }
        if ($shelf->name === '#') {
            $shelf->name = 'shelf '.Shelf::generation();
        }
        $shelf->name = $this->names->named($shelf);
    }

    public function created(Shelf $shelf): void
    {
        Shelf::bumpGeneration();
    }

    private function standsDown(): bool
    {
        return self::$standing > 0;
    }
}
