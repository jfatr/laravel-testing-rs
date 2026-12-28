<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class OrderLine extends Model
{
    use HasFactory;

    protected $guarded = [];

    protected static function booted(): void
    {
        static::created(fn (OrderLine $line) => $line->order->count());
        static::deleted(function (OrderLine $line): void {
            Tag::query()->first()?->increment('used', 2);
        });
        // This one writes to the cache, which has no Rust: the report says it.
        static::updated(function (OrderLine $line): void {
            cache()->put('lines', $line->id);
        });
    }

    public function order(): BelongsTo
    {
        return $this->belongsTo(Order::class);
    }
}
