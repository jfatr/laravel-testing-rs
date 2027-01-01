<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\ClosedObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** An event of its own that the application hears. */
#[ObservedBy(ClosedObserver::class)]
class Closed extends Model
{
    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
