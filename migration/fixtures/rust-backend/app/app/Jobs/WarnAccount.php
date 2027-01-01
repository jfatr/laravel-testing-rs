<?php

namespace App\Jobs;

use App\Models\User;

class WarnAccount extends AccountJob
{
    public function __construct(public int $id) {}

    public function handle(): void
    {
        User::whereKey($this->id)->update(['name' => $this->says()]);
    }

    protected function says(): string
    {
        return 'warned';
    }
}
