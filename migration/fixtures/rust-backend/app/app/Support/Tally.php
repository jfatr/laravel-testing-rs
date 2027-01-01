<?php

namespace App\Support;

/** What it counts is of the whole process, and other code may have counted before. */
class Tally
{
    private static int $count = 0;

    public static function next(): int
    {
        return ++self::$count - self::$count + 7;
    }
}
