<?php
namespace App\Models\Edge;

use App\Enums\Tier;
use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

// What a row is born with: an empty object is no empty list, and the original of a new one is its default.
class Shaped extends Model
{
    protected $table = 'shapes';
    protected $guarded = [];
    public $timestamps = false;
    protected $attributes = ['state'=>'free','shape'=>'{}','nested'=>'{"a":{},"b":[]}'];
    protected $casts = ['state'=>Tier::class];

    protected static function booted(): void
    {
        static::created(function (Shaped $row): void {
            Trail::query()->create(['event'=>$row->getRawOriginal('state'),'about'=>$row->getRawOriginal('label') === null ? 'none' : 'some','order_id'=>$row->id]);
        });
    }
}
