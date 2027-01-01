<?php

namespace App\Models\Volumes;

use App\Observers\Volumes\LabelledObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

/** What its data objects say, in its columns and in their JSON. */
#[ObservedBy(LabelledObserver::class)]
class Labelled extends Model
{
    protected $table = 'volumes';

    protected $guarded = [];

    protected $casts = ['label' => 'array'];
}
