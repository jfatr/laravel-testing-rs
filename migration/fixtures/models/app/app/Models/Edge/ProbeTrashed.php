<?php
namespace App\Models\Edge;

use App\Models\Order;
use Illuminate\Database\Eloquent\Model;

class ProbeTrashed extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (ProbeTrashed $row): void { Order::query()->onlyTrashed()->update(['state'=>'archived']); });
    }
}
