<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\Relations\MorphTo;

/** Of a draft or of none, and about a model of any class. */
class Remark extends Model
{
    public $timestamps = false;

    protected $guarded = [];

    public function draft(): BelongsTo
    {
        return $this->belongsTo(Draft::class);
    }

    public function about(): MorphTo
    {
        return $this->morphTo();
    }
}
