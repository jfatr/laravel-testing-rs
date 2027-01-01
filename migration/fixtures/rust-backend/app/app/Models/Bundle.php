<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

/** An owner without observers, whose factory works out its columns one after another. */
class Bundle extends Model
{
    use HasFactory;

    protected $table = 'owners';

    protected $guarded = [];
}
