<?php

namespace App\Jobs;

use Illuminate\Bus\Batchable;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

/** The PHP application only dispatches it in a batch; the Rust one, alone. */
class CountAccount implements ShouldQueue
{
    use Batchable, Queueable;

    /** Without a limit: it is tried until its time ends. */
    public int $tries = 0;

    public function __construct(public int $id) {}

    public function retryUntil(): \DateTimeInterface
    {
        return now()->addMinutes(30);
    }

    public function handle(): void {}
}
