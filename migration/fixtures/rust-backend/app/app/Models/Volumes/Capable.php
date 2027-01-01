<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\CapableObserver;
use App\Support\HasFeatures;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** What it can do, which an object of its trait says. */
#[ObservedBy(CapableObserver::class)]
class Capable extends Model
{
    use HasFeatures;

    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
