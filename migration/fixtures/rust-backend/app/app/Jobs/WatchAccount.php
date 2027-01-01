<?php

namespace App\Jobs;

use Illuminate\Bus\Batchable;

/** One that does nothing once its batch is cancelled. */
class WatchAccount extends AccountJob
{
    use Batchable;

    public function __construct(public int $id) {}

    public function handle(): void
    {
        if ($this->batch()?->cancelled()) {
            return;
        }
    }
}
