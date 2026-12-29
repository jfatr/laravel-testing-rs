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
        static::created(function (ProbeDigest $row): void { Trail::query()->create(['event'=>md5($row->name),'about'=>'md5','order_id'=>$row->id]); });
    }
}
