<?php

namespace App\Jobs;

class CloseAccount extends AccountJob
{
    public function __construct(public int $id) {}

    public function handle(): void {}
}
