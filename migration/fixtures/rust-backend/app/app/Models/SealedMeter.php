<?php

namespace App\Models;

use App\Support\Sealing;
use Illuminate\Database\Eloquent\Model;

/** A meter whose name stays while the context seals it. */
class SealedMeter extends Model
{
    protected $table = 'meters';

    protected $guarded = [];

    protected static function booted(): void
    {
        static::updating(function (SealedMeter $meter): bool {
            return ! Sealing::active() || $meter->getOriginal('name') === 'free';
        });
    }
}
