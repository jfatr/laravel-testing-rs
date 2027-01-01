<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldBeUniqueUntilProcessing;

class RefreshAccount extends AccountJob implements ShouldBeUniqueUntilProcessing
{
    public function __construct(public int $id, public string $reason) {}

    public function uniqueId(): string
    {
        return (string) $this->id;
    }

    public function handle(): void {}
}
