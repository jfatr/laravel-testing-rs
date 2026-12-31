<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\SoftDeletes;

/** One of many of a meter, which is deleted without losing its row. */
class Reading extends Model
{
    use SoftDeletes;

    protected $guarded = [];

    /** The one that this one is instead of, which may be deleted. */
    public function replaced(): BelongsTo
    {
        return $this->belongsTo(self::class, 'replaced_id')->withTrashed();
    }
}
