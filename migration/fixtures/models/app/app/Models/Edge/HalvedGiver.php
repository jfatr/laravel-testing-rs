<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class HalvedGiver extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (HalvedGiver $row): void { Halved::query()->create(['name'=>'halved','copy'=>' x ']); });
    }
}
