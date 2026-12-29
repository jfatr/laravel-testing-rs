<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class NullGiver extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (NullGiver $row): void { NullCasted::query()->create(['name'=>'null','code'=>null]); });
    }
}
