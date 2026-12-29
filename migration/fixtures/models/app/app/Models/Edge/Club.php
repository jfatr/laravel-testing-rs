<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsToMany;

class Club extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected static function booted(): void
    {
        static::updated(fn (Club $club) => $club->activeMembers()->detach());
    }

    public function activeMembers(): BelongsToMany
    {
        return $this->belongsToMany(Person::class, 'club_person')->wherePivotNull('ended_at');
    }
}
