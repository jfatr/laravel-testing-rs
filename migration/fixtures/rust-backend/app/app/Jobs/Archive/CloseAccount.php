<?php

namespace App\Jobs\Archive;

use App\Jobs\AccountJob;

/** The application dispatches the other one, which has the same short name. */
class CloseAccount extends AccountJob
{
    public function __construct(public int $id) {}

    public function handle(): void {}
}
