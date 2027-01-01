<?php

namespace App\Features;

use App\Models\User;

class NewDashboard
{
    public function resolve(User $user): bool
    {
        return str_starts_with($user->email, 'staff');
    }
}
