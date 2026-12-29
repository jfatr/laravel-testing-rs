<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class Plant extends Model
{
    protected $guarded = [];
    public $timestamps = false;

    public function plot(): BelongsTo
    {
        return $this->belongsTo(Plot::class);
    }

    public function rename(): void
    {
        $this->plot()->update(['name'=>'of '.$this->name]);
    }
}
