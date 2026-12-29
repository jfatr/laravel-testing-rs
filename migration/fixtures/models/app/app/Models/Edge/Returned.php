<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\{Model, SoftDeletes};

class Returned extends Model
{
    use SoftDeletes;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::restored(function (Returned $row): void {
            if ($row->wasChanged('deleted_at')) Trail::query()->create(['event'=>'returned','about'=>'x','order_id'=>$row->id]);
        });
    }
}
