<?php

namespace App\Models;

use App\Enums\Mood;
use App\Observers\ErrandObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

/** An item whose observer asks a service what its status is. */
#[ObservedBy(ErrandObserver::class)]
class Errand extends Model
{
    use SoftDeletes;

    public const array MOODS = ['late' => Mood::Bad, 'soon' => Mood::Good];

    protected $table = 'items';

    protected $guarded = [];

    protected $attributes = ['status' => Mood::Good];

    protected $casts = ['status' => Mood::class];

    public function mood(): ?Mood
    {
        return $this->status ?? self::MOODS[mb_strtolower($this->name ?? '')] ?? null;
    }
}
