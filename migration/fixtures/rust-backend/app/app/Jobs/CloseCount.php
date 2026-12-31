<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

/** What a batch dispatches when it ends. */
class CloseCount implements ShouldQueue
{
    use Queueable;

    public function handle(): void {}
}
