<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeRound extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ProbeRound $row): void { ProbeFlat::query()->create(['name'=>'rounded','rate'=>round($row->rate)]); });
    }
}
