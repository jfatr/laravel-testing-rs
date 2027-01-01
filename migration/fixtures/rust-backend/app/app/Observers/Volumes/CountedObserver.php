<?php

namespace App\Observers\Volumes;

use App\Models\Volumes\Counted;
use App\Support\Tally;

class CountedObserver
{
    public function creating(Counted $volume): void
    {
        $volume->number = Tally::next();
    }
}
