<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ShoutGiven extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ShoutGiven $row): void { Shout::query()->create(['name'=>'given','code'=>$row->name]); });
    }
}
