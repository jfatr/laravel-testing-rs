<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

class Basket extends Model
{
    protected $guarded = [];
    protected static function booted(): void
    {
        static::created(fn (Basket $basket) => $basket->eggs()->create(['basket_id'=>99,'note'=>'new']));
    }

    public function eggs(): HasMany
    {
        return $this->hasMany(Egg::class);
    }
}
