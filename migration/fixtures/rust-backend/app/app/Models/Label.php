<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;

/** A mass assignment leaves its level out. */
class Label extends Model
{
    protected $fillable = ['name', 'slug'];

    public function getRouteKeyName(): string
    {
        return 'slug';
    }

    public function drafts(): BelongsToMany
    {
        return $this->belongsToMany(Draft::class)->withPivot('level')->withTimestamps();
    }
}
