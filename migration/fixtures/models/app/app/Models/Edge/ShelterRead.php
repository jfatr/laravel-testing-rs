<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class ShelterRead extends Model
{
    protected $table = 'eggs';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::creating(function (ShelterRead $row): void { $row->note = $row->basket->name; });
    }

    public function basket(): BelongsTo
    {
        return $this->belongsTo(Basket::class)->withDefault(['name'=>'none']);
    }
}
