<?php
namespace App\Models\Edge;

use App\Models\Tag;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;

// The current time in a pivot and in a query, of a model whose dates have a fraction.
class Ticking extends Model
{
    use HasFactory;

    protected $table = 'ticks';
    protected $guarded = [];
    protected $dateFormat = 'Y-m-d H:i:s.u';
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (Ticking $row): void { $row->tags()->attach([1]); });
    }

    public function tags(): BelongsToMany { return $this->belongsToMany(Tag::class, 'tag_tick', 'tick_id', 'tag_id')->withTimestamps(); }

    public function scopeLate($query) { return $query->where('starts_at', '>', now()); }

    public function turn(): void { Ticking::query()->where('starts_at', '>', now()->subMinute())->update(['seen_at'=>now()->subHour()]); }

    public function see(): void { $this->update(['seen_at'=>now()->subMinute()]); }
}
