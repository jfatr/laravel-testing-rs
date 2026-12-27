<?php

namespace App\Events;

use Illuminate\Foundation\Events\Dispatchable;

class AccountSynced
{
    use Dispatchable;

    public function __construct(public int $id) {}
}
