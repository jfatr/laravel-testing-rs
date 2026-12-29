<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

// Before it is there, only its parent knows where it goes.
class Shoot extends Model
{
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::creating(function (Shoot $shoot): void { $shoot->name = $shoot->plot?->name; });
    }

    public function plot(): BelongsTo
    {
        return $this->belongsTo(Plot::class);
    }
}
