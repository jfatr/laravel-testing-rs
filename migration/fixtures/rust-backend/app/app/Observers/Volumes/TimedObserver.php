<?php

namespace App\Observers\Volumes;

use App\Models\Volumes\Timed;
use App\Support\Moments;

class TimedObserver
{
    public function creating(Timed $volume): void
    {
        $volume->label = (new Moments)->all();
    }
}
