<?php

namespace App\Listeners;

use App\Events\VolumeClosed;
use App\Models\Series;

class CloseSeries
{
    public function handle(VolumeClosed $event): void
    {
        Series::create(['name' => $event->name, 'next' => 0]);
    }
}
