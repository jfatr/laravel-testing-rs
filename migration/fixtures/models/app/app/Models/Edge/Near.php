<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

class Near extends Model
{
    use SoftDeletes;

    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::restored(function (Near $near): void {
            if ($near->wasChanged('deleted_at')) Trail::query()->create(['event'=>'back','about'=>'x','order_id'=>$near->id]);
        });
    }
}
