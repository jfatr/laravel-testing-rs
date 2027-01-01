<?php

namespace App\Observers\Stock;

use Illuminate\Database\Eloquent\Model;

class CountObserver
{
    private static int $seen = 0;

    public function creating(Model $row): void
    {
        self::$seen++;
        $row->log .= 'seen '.self::$seen.';';
    }
}
