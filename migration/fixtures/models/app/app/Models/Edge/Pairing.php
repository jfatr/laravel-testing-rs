<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;

// Two equal rows of a pivot that takes one: neither stays.
class Pairing extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    protected static function booted(): void
    {
        static::created(function (Pairing $row): void {
            try { $row->trails()->attach([1, 1]); } catch (\Throwable) {}
            $row->trails()->attach([1, 2]);
        });
    }

    public function trails(): BelongsToMany
    {
        return $this->belongsToMany(Trail::class, 'pairings', 'third_id', 'trail_id');
    }
}
