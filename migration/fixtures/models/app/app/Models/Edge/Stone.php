<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\SoftDeletes;

// PHP says forceDeleting before it raises the flag, and forceDeleted once it has lowered it.
class Stone extends Model
{
    use SoftDeletes;

    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::forceDeleting(function (Stone $stone): void {
            if ($stone->isForceDeleting()) Trail::query()->create(['event'=>'before','about'=>'x','order_id'=>$stone->id]);
        });
        static::forceDeleted(function (Stone $stone): void {
            if ($stone->isForceDeleting()) Trail::query()->create(['event'=>'after','about'=>'x','order_id'=>$stone->id]);
        });
    }
}
