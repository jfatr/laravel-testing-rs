<?php

namespace App\Models;

use App\Observers\ShelfObserver;
use Franzose\ClosureTable\Models\Entity;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;

/** A row of a tree, whose place and ancestors a package keeps. */
#[ObservedBy(ShelfObserver::class)]
class Shelf extends Entity
{
    protected $table = 'shelves';

    protected $fillable = ['name'];

    private static int $generation = 0;

    /** What was read before may have changed. */
    public static function bumpGeneration(): void
    {
        self::$generation++;
    }

    public static function generation(): int
    {
        return self::$generation;
    }
}
