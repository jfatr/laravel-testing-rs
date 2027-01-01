<?php

namespace App\Observers\Volumes;

use App\Enums\Feature;
use App\Events\VolumeAdded;
use App\Models\Volumes\Capable;
use App\Support\LoudMark;

class CapableObserver
{
    public function creating(Capable $volume): void
    {
        $mark = new LoudMark($volume->name);
        $volume->number = $volume->features()->allows(Feature::Numbers) ? 1 : 0;
        $volume->code = $mark.' '.$mark->feature->text();
        event(new VolumeAdded($volume->name));
        VolumeAdded::dispatch($volume->name);
        $volume->log = 'told';
    }
}
