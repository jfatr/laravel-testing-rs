<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Model;

class CachedRead extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (CachedRead $row): void { Trail::query()->create(['event'=>'cached','about'=>$row->name,'order_id'=>$row->id]); });
    }

    protected function name(): Attribute
    {
        return Attribute::make(get: fn (string $value) => $value, set: fn (string $value) => strtolower($value))->shouldCache();
    }
}
