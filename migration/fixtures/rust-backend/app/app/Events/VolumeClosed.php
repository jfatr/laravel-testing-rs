<?php

namespace App\Events;

use Illuminate\Foundation\Events\Dispatchable;

class VolumeClosed
{
    use Dispatchable;

    public function __construct(public string $name) {}
}
