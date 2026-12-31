<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasOne;
use Staudenmeir\EloquentJsonRelations\HasJsonRelationships;

/** The meters again, with the relations of a package, whose has() finds any of many in PostgreSQL. */
class Dial extends Model
{
    use HasJsonRelationships;

    protected $table = 'meters';

    protected $guarded = [];

    public function newestReading(): HasOne
    {
        return $this->hasOne(Reading::class, 'meter_id')->latestOfMany();
    }
}
