<?php

namespace App\Jobs;

use Illuminate\Bus\Batchable;
use Illuminate\Contracts\Queue\ShouldQueue;
use Illuminate\Foundation\Queue\Queueable;

/** The PHP application only dispatches it in a batch; the Rust one, alone. */
class CountAccount implements ShouldQueue
{
    use Batchable, Queueable;

    public function __construct(public int $id) {}

    public function handle(): void {}
}
