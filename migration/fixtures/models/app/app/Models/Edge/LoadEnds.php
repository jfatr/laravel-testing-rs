<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class LoadEnds extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::deleting(fn (LoadEnds $row) => $row->load('logs'));
        static::deleting(function (LoadEnds $row): void { Trail::query()->create(['event'=>'second','about'=>'Load','order_id'=>$row->id]); });
    }

    public function logs(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id');
    }
}
