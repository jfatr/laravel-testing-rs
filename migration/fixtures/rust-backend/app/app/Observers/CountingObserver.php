<?php

namespace App\Observers;

use Illuminate\Database\Eloquent\Model;

/** Its children count in the same place. */
abstract class CountingObserver
{
    public static int $all = 0;

    public function creating(Model $row): void
    {
        self::$all++;
        $row->log .= 'all '.self::$all.';';
    }
}
