<?php

namespace App\Exceptions;

use RuntimeException;

class NotEnoughSeats extends RuntimeException
{
    /** @param list<string> $without */
    public static function for(string $plan, array $without): self
    {
        sort($without);

        return new self(sprintf('The plan %s has no seat for [%s].', $plan, implode(', ', $without)));
    }
}
