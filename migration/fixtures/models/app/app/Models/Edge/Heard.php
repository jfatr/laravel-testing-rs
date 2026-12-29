<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class Heard extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected $dispatchesEvents = ['created'=>\App\Events\HeardMade::class];

    protected static function booted(): void
    {
        \Illuminate\Support\Facades\Event::listen(\App\Events\Made::class, static function (\App\Events\Made $event): void {
            Trail::query()->create(['event'=>'heard','about'=>'x','order_id'=>1]);
        });
    }
}
