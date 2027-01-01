<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

/** The visits that a query finds by itself are only the late ones. */
class RecentVisit extends Visit
{
    protected static function booted(): void
    {
        static::addGlobalScope('recent', fn (Builder $query) => $query->where('last_activity', '>', 5));
    }

    /** @return BelongsTo<Member, $this> */
    public function guest()
    {
        // Its key has another name.
        return $this->belongsTo(Member::class, 'user_id');
    }
}
