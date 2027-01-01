<?php

namespace App\Models\Clippings;

use Illuminate\Database\Eloquent\Concerns\HasUuids;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\MorphMany;

/** Its key is a text, which the class makes. */
class Source extends Model
{
    use HasUuids;

    protected $guarded = [];

    public function clippings(): MorphMany
    {
        return $this->morphMany(Clipping::class, 'about');
    }
}
