<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class BinnedAsker extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (BinnedAsker $row): void { Binned::query()->where(fn ($q) => $q->onlyTrashed())->update(['code'=>'archived']); });
    }
}
