<?php

namespace App\Observers\Volumes;

use App\Events\VolumeClosed;
use App\Models\Volumes\Closed;

class ClosedObserver
{
    public function creating(Closed $volume): void
    {
        VolumeClosed::dispatch($volume->name);
        $volume->number = 7;
    }
}
