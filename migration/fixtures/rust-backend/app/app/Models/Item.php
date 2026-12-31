<?php

namespace App\Models;

use App\Enums\Mood;
use App\Observers\ItemObserver;
use App\Observers\Stock\CountObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;
use Illuminate\Database\Eloquent\SoftDeletes;

#[ObservedBy([CountObserver::class, ItemObserver::class])]
class Item extends Model
{
    use SoftDeletes;

    protected $guarded = [];

    protected $casts = ['made_on' => 'date', 'status' => Mood::class, 'notes' => 'array'];

    public function owner(): BelongsTo
    {
        return $this->belongsTo(Owner::class);
    }

    public function getNameAttribute(string $value): string
    {
        return strtoupper($value);
    }
}
