<?php

namespace App\Exceptions;

use RuntimeException;

/** Says its seat in a property of its own, which only its constructor fills. */
class SeatTaken extends RuntimeException
{
    public function __construct(public readonly int $seat)
    {
        parent::__construct('The seat '.$seat.' is taken.');
    }
}
