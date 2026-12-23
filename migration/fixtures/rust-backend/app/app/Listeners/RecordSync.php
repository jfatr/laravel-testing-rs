<?php

namespace App\Listeners;

use App\Events\AccountSynced;
use Illuminate\Contracts\Queue\ShouldQueue;

class RecordSync implements ShouldQueue
{
    public function handle(AccountSynced $event): void {}
}
