<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class UnsetEnds extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::deleting(fn (UnsetEnds $row) => $row->unsetRelation('logs'));
        static::deleting(function (UnsetEnds $row): void { Trail::query()->create(['event'=>'second','about'=>'Unset','order_id'=>$row->id]); });
    }

    public function logs(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id');
    }
}
