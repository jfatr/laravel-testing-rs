<?php

namespace App\Models;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;
use Illuminate\Database\Eloquent\Relations\HasMany;
use Illuminate\Database\Eloquent\Relations\HasOne;
use Illuminate\Support\Facades\App;

/** The meters again, with relations that are more than a key. */
class Gauge extends Model
{
    protected $table = 'meters';

    protected $guarded = [];

    public function latestReadings(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->latest('taken_on')->limit(3);
    }

    public function scores(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->distinct();
    }

    public function laterReadings(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->orderBy('id')->offset(2)->limit(2);
    }

    /** Each probe of its readings, and the readings that it has through them. */
    public function probed(): BelongsToMany
    {
        return $this->belongsToMany(Probe::class, 'readings', 'meter_id', 'probe_id')->limit(2);
    }

    public function firstProbed(): BelongsToMany
    {
        return $this->belongsToMany(Probe::class, 'readings', 'meter_id', 'probe_id')->withPivot('score')->orderByPivot('score')->limit(1);
    }

    public function joinedReadings(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->join('probes', 'probes.id', '=', 'readings.probe_id');
    }

    /** Those with its own name, which only the model that is asked says. */
    public function namedReadings(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->where('label', $this->name)->where('kind', '!=', 'void')->orderByDesc('id');
    }

    /** The name is read for something else than a condition. */
    public function longReadings(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->where('score', '>', strlen($this->name));
    }

    /** The clock is read by another method. */
    public function pastReadings(): HasMany
    {
        return $this->until($this->hasMany(Reading::class, 'meter_id'));
    }

    public function latestPastReadings(): HasMany
    {
        return $this->pastReadings()->orderByDesc('id');
    }

    private function until(HasMany $readings): HasMany
    {
        return $readings->where('taken_on', '<=', now()->toDateTimeString());
    }

    public function readingsOfLanguage(): HasMany
    {
        return $this->hasMany(Reading::class, 'meter_id')->where('label', App::getLocale());
    }

    public function paidReading(): HasOne
    {
        return $this->hasOne(Reading::class, 'meter_id')->where('kind', 'paid')->withDefault(['label' => 'none yet', 'score' => 3]);
    }

    public function freeReading(): HasOne
    {
        return $this->hasOne(Reading::class, 'meter_id')->withDefault();
    }

    public function computedReading(): HasOne
    {
        return $this->hasOne(Reading::class, 'meter_id')->withDefault(fn (Reading $reading) => $reading->forceFill(['label' => 'computed']));
    }

    /** It does something, and it is no relation. */
    public function forgetReadings(): mixed
    {
        return $this->hasMany(Reading::class, 'meter_id')->forceDelete();
    }
}
