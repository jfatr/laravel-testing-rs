<?php

namespace App\Support;

use Illuminate\Support\Facades\Context;

/** Whether the rows are sealed now, which is kept in the context. */
class Sealing
{
    private const string KEY = 'sealing';

    public static function active(): bool
    {
        return Context::get(self::KEY, false) === true;
    }
}
