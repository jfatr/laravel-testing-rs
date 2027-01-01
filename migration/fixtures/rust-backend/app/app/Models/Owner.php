<?php

namespace App\Models;

use App\Observers\OwnerObserver;
use App\Observers\People\CountObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Model;

#[ObservedBy([CountObserver::class, OwnerObserver::class])]
class Owner extends Model
{
    protected $guarded = [];

    protected $casts = ['notes' => 'array'];
}
