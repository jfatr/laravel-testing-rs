<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\HasMany;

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

    public function logs(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id')->where(fn ($q) => $q->where('event', 'a')->whereNot('about', 'b'));
    }
}
