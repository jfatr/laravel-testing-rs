<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

/** The readings again, of a gauge that may not be there. */
class Sample extends Model
{
    protected $table = 'readings';

    protected $guarded = [];

    public function gauge(): BelongsTo
    {
        return $this->belongsTo(Gauge::class, 'replaced_id')->withDefault(['name' => 'Guest']);
    }
}
