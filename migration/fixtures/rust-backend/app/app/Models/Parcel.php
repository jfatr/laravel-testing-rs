<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

/** An item that every query gives with its owner. */
class Parcel extends Model
{
    protected $table = 'items';

    protected $guarded = [];

    protected $with = ['owner:id,name'];

    public function owner(): BelongsTo
    {
        return $this->belongsTo(Owner::class);
    }

    public function sender(): BelongsTo
    {
        return $this->belongsTo(Owner::class, 'owner_id');
    }
}
