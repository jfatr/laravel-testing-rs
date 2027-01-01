<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\TimedObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** Nothing says in the array of its method which text is a date. */
#[ObservedBy(TimedObserver::class)]
class Timed extends Model
{
    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
