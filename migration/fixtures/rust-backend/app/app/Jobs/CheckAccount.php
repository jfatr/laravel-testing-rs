<?php

namespace App\Jobs;

use Illuminate\Contracts\Queue\ShouldBeUnique;

class CheckAccount extends AccountJob implements ShouldBeUnique
{
    public int $uniqueFor = 60;

    public function __construct(public int $id) {}

    public function uniqueId(): string
    {
        return (string) $this->id;
    }

    public function handle(): void {}
}
