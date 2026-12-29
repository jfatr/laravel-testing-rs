<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class PairGiver extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (PairGiver $row): void { Paired::query()->create(['name'=>'pair','code'=>'x']); });
    }
}
