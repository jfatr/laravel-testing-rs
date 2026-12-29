<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

#[\Illuminate\Database\Eloquent\Attributes\ObservedBy(\App\Observers\RockObserver::class)]
class Rock extends Model
{
    public $timestamps = false;
    protected $guarded = [];
}
