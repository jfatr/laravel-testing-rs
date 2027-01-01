<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\CountedObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** Its number is of a class that counts for the whole process. */
#[ObservedBy(CountedObserver::class)]
class Counted extends Model
{
    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
