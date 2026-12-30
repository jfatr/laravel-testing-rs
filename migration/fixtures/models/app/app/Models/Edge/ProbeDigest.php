<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class ProbeDigest extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ProbeDigest $row): void { Trail::query()->create(['event'=>sha1($row->name),'about'=>'sha1','order_id'=>$row->id]); });
    }
}
