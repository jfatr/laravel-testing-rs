<?php

namespace App\Models;

use App\Casts\Labels;
use Illuminate\Database\Eloquent\Model;

/** An item whose notes are a list, even without any. */
class Ticket extends Model
{
    protected $table = 'items';

    protected $guarded = [];

    protected $casts = ['notes' => Labels::class];
}
