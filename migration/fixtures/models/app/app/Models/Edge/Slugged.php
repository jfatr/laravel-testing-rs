<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class Slugged extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected $table = 'slugged';

    protected static function booted(): void
    {
        static::created(function (Slugged $one): void {
            Trail::query()->create(['event'=>'slug','about'=>$one->slug,'order_id'=>$one->id]);
        });
    }

    public function getSlugAttribute(string $value): string
    {
        return strtoupper($value);
    }
}
