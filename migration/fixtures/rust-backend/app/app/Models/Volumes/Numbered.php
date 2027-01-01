<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\NumberedObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** The next number of its series, which a service gives. */
#[ObservedBy(NumberedObserver::class)]
class Numbered extends Model
{
    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
