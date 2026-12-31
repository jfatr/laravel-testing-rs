<?php

namespace App\Models;

use App\Enums\Plan;
use Illuminate\Database\Eloquent\Model;

/** Its column has a default here and another one in its table. */
class Stamp extends Model
{
    protected $guarded = [];

    protected $attributes = ['plan' => Plan::Team->value];
}
