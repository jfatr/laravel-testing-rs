<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeCastCreate extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ProbeCastCreate $row): void { ProbeCasted::query()->create(['code'=>'ab-1']); });
    }
}
