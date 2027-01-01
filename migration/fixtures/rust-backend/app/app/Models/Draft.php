<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\SoftDeletes;

/** Its deletions have a column of another name, beside one that is called as Laravel's. */
class Draft extends Model
{
    use HasFactory;
    use SoftDeletes;

    public const DELETED_AT = 'archived_at';

    protected $guarded = [];

    public function labels(): BelongsToMany
    {
        return $this->belongsToMany(Label::class)->withPivot('level')->withTimestamps();
    }

    public function remarks(): HasMany
    {
        return $this->hasMany(Remark::class);
    }
}
