<?php

namespace App\Jobs;

use Illuminate\Foundation\Bus\Dispatchable;

/** It isn't ShouldQueue: PHP runs it at once. */
class AuditAccount
{
    use Dispatchable;

    public function __construct(public int $id) {}

    public function handle(): void {}
}
