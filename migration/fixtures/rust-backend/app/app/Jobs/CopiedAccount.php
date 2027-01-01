<?php

namespace App\Jobs;

class CopiedAccount extends AccountJob
{
    public function __construct(public int $id, public int $copies = 0) {}

    public function __clone()
    {
        $this->copies++;
    }

    public function handle(): void {}
}
