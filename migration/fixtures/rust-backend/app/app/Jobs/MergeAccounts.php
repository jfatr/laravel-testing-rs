<?php

namespace App\Jobs;

use App\Models\User;

/** Two parameters of one model: the class doesn't say whose the field is. */
class MergeAccounts extends AccountJob
{
    public function __construct(public User $kept, public ?User $gone = null) {}

    public function handle(): void {}
}
