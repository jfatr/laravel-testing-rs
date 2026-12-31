<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\HasOne;
use Illuminate\Database\Eloquent\Relations\HasOneThrough;
use Illuminate\Database\Eloquent\Relations\MorphOne;

/** Its relations are each of one of its readings. */
class Meter extends Model
{
    protected $guarded = [];

    /** The deleted ones too. */
    public function allReadings(): HasMany
    {
        return $this->hasMany(Reading::class)->withTrashed()->where('score', '>', 1);
    }

    /** Two may have the same score: it is the last of them. */
    public function topReading(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany('score', 'max');
    }

    public function lowReading(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany('score', 'min');
    }

    public function latestReading(): HasOne
    {
        return $this->hasOne(Reading::class)->latestOfMany('taken_on');
    }

    public function oldestReading(): HasOne
    {
        return $this->hasOne(Reading::class)->oldestOfMany(['taken_on', 'score']);
    }

    public function dearReading(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany(['score' => 'max', 'taken_on' => 'min']);
    }

    public function topPaidReading(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany(['score' => 'max'], fn (Builder $query) => $query->where('kind', 'paid')->whereNotNull('taken_on'));
    }

    /** The top one, when it is a paid one. */
    public function topIfPaid(): HasOne
    {
        return $this->topReading()->where('kind', 'paid');
    }

    public function topOfAll(): HasOne
    {
        return $this->hasOne(Reading::class)->withTrashed()->ofMany('score', 'max');
    }

    public function topDeleted(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany(['score' => 'max'], fn (Builder $query) => $query->onlyTrashed())->withTrashed();
    }

    public function topOwned(): MorphOne
    {
        return $this->morphOne(Reading::class, 'owner')->ofMany('score', 'max');
    }

    public function probeReading(): HasOneThrough
    {
        return $this->hasOneThrough(Reading::class, Probe::class)->latestOfMany();
    }

    /** Those of the past are others each day. */
    public function pastReading(): HasOne
    {
        return $this->hasOne(Reading::class)->ofMany(['taken_on' => 'max'], fn (Builder $query) => $query->where('taken_on', '<', now()));
    }
}
