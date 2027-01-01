<?php

namespace App\Jobs;

use App\Exceptions\NotEnoughSeats;
use App\Models\User;

class RenameAccount extends AccountJob
{
    public function __construct(public int $id, public string $name) {}

    public function handle(): void
    {
        if ($this->name === '') {
            throw new NotEnoughSeats('Nobody is called so.');
        }
        User::query()->findOrFail($this->id)->update(['name' => $this->name]);
    }
}
