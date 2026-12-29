<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;

class Journal extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::created(function (Journal $journal): void {
            Trail::query()->create(['event'=>'journal','about'=>'x','order_id'=>$journal->id]);
            cache()->put('journal', $journal->id);
        });
    }
}
