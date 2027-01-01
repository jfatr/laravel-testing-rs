<?php

namespace App\Jobs;

use App\Models\User;
use Illuminate\Bus\Batchable;

/** One of a batch, which writes a row and asks nothing of its batch. */
class SignAccount extends AccountJob
{
    use Batchable;

    public function __construct(public int $id, public string $sign) {}

    public function handle(): void
    {
        $user = User::findOrFail($this->id);
        $user->update(['name' => "{$user->name}{$this->sign}"]);
    }
}
