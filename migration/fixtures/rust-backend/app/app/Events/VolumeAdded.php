<?php

namespace App\Events;

use Illuminate\Foundation\Events\Dispatchable;

class VolumeAdded
{
    use Dispatchable;

    public function __construct(public string $name) {}
}
