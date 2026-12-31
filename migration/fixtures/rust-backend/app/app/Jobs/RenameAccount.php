<?php

namespace App\Jobs;

use App\Models\User;

class RenameAccount extends AccountJob
{
    public function __construct(public int $id, public string $name) {}

    public function handle(): void
    {
        User::query()->findOrFail($this->id)->update(['name' => $this->name]);
    }
}
