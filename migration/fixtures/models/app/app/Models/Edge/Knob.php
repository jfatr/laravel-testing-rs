<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Knob extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::created(function (Knob $knob): void {
            Door::query()->first()?->update(['label'=>'new','locked'=>0]);
        });
    }
}
