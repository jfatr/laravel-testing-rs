<?php

namespace App\Exceptions;

class NoSeries extends \RuntimeException
{
    public static function of(string $prefix): self
    {
        return new self("no series for {$prefix}");
    }
}
