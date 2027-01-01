<?php

namespace App\Jobs;

use App\Models\User;

/** Whose account it is has another name in Rust, which the class of the model says. */
class GreetAccount extends AccountJob
{
    public function __construct(public User $recipient, public string $greeting) {}

    public function handle(): void
    {
        $this->recipient->update(['name' => "{$this->greeting} {$this->recipient->name}"]);
    }
}
