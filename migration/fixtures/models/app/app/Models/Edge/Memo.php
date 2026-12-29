<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class Memo extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected $dispatchesEvents = ['created'=>\App\Events\MemoMade::class];

    protected static function booted(): void
    {
        \Illuminate\Support\Facades\Event::listen(\App\Events\MemoMade::class, static function (\App\Events\MemoMade $event): void {
            Trail::query()->create(['event'=>'made','about'=>'x','order_id'=>$event->memo->id]);
        });
    }
}
