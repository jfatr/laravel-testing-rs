<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Pa extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::deleting(function (Pa $pa): void {
            $pa->kids()->orderBy('id')->get()->each(function (Kid $kid): void {
                if ($kid->keep === 1) return;
                $kid->delete();
            });
            Trail::query()->create(['event'=>'after','about'=>'x','order_id'=>$pa->id]);
        });
    }

    public function kids(): HasMany
    {
        return $this->hasMany(Kid::class);
    }
}
