<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphTo;

// The number of its subject's class is in a column of numbers.
class Reaction extends Model
{
    protected $guarded = [];

    public function subject(): MorphTo
    {
        return $this->morphTo();
    }
}
