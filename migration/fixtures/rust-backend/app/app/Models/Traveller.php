<?php

namespace App\Models;

use App\Casts\Abroad;
use Illuminate\Database\Eloquent\Model;

/** A user whose timestamps are kept in the time of another place. */
class Traveller extends Model
{
    protected $table = 'users';

    protected $guarded = [];

    protected function casts(): array
    {
        return ['created_at' => Abroad::class, 'updated_at' => Abroad::class];
    }
}
