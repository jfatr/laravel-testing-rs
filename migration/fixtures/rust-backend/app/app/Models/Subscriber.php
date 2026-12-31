<?php

namespace App\Models;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Model;

/** A user whose name is that of a plan. */
class Subscriber extends Model
{
    protected $table = 'users';

    protected function casts(): array
    {
        return ['name' => Plan::class];
    }
}
