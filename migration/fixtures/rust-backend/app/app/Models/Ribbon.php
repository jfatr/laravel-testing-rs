<?php

namespace App\Models;

use App\Casts\Signed;
use Illuminate\Database\Eloquent\Model;

/** An item whose notes have its name. */
class Ribbon extends Model
{
    protected $table = 'items';

    protected $guarded = [];

    protected $casts = ['notes' => Signed::class];
}
