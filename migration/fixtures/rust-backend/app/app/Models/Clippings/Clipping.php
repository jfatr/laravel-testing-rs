<?php

namespace App\Models\Clippings;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;

/** About a model of any class, by a key of any type. */
class Clipping extends Model
{
    protected $guarded = [];

    public function about(): MorphTo
    {
        return $this->morphTo();
    }
}
