<?php

namespace App\Support;

use App\Models\User;
use App\Notifications\AccountOpened;
use Illuminate\Support\Facades\Notification;

class Accounts
{
    public static function assertNotified(User $user): void
    {
        Notification::assertSentTo($user, AccountOpened::class);
        Notification::assertCount(1);
    }
}
