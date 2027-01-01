<?php
namespace App\Models\Edge;

use App\Models\{Tag, Trail};
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\{BelongsToMany, HasMany};

class ProbeScopes extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['active'=>'boolean'];

    public function scopeFlagged(Builder $query, ?bool $flag): void
    {
        if ($flag === false) { $query->where('active', false); }
    }

    public function scopeMix(Builder $query): Builder
    {
        return $query->where('name', 'a')->orWhere('name', 'b')->where(fn ($q) => $q->where('label', 'c'));
    }

    public function scopePicky(Builder $query, bool $a, bool $b): Builder
    {
        return $query->when($a, function ($q) use ($b) {
            if ($b) { return $q->where('size', 1); }
            return $q->where('size', 2);
        });
    }

    public function scopeOver(Builder $query, ?float $min): Builder
    {
        return $query->when($min, fn ($q) => $q->where('total', '>=', $min));
    }

    // An `or` at the start joins what comes before it, which a scope does not know.
    public function scopeOrPinned(Builder $query): void { $query->orWhere('active', true); }
    public function scopeVisible(Builder $query): void { $query->where('name', 'a')->orPinned(); }
    public function scopeOrLogged(Builder $query): void { $query->whereHas('logs', fn ($q) => $q->orWhere('about', 'b')); }
    public function loud(): int { return $this->logs()->orWhere('event', 'd')->count(); }

    public function scopeSized(Builder $query): void { $query->whereBetween('size', [1, 2]); }
    public function scopeUnsized(Builder $query): void { $query->whereBetween('size', [1, 2], 'and', true); }
    public function scopeOrUnnamed(Builder $query): void { $query->where('size', 1)->whereNull('name', 'or'); }
    public function scopeNotIn(Builder $query): void { $query->whereIn('size', [1], 'and', true); }
    public function scopeOrSize(Builder $query): void { $query->where('name', 'a')->where('size', '=', 2, 'or'); }

    // A limit below zero is none.
    public function scopeTop(Builder $query, int $many): void { $query->orderBy('id')->limit($many); }
    public function scopeFew(Builder $query): void { $query->limit(3)->limit(-1); }

    public function ranked(): BelongsToMany
    {
        return $this->belongsToMany(Tag::class, 'order_tag', 'order_id', 'tag_id')->withTimestamps()->wherePivot('rank', 5)->orderByPivot('created_at');
    }

    public function told(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id')->orderBy('trails.about');
    }

    public function logs(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id')->where(fn ($q) => $q->where('event', 'a')->whereNot('about', 'b'));
    }
}
