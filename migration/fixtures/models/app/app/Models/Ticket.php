<?php
namespace App\Models;

use App\Enums\Tier;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\{BelongsTo, HasMany};
use Illuminate\Support\Str;

class Ticket extends Model
{
    use HasFactory;

    protected $guarded = [];
    protected $casts = ['tier'=>Tier::class];

    // Two columns by one.
    protected function title(): Attribute
    {
        return Attribute::make(set: fn (string $value) => ['title'=>trim($value),'slug'=>Str::slug($value)]);
    }

    public function setCodeAttribute(string $value): void
    {
        $this->attributes['code'] = strtoupper($value);
        $this->attributes['code_hash'] = hash('sha256', $value);
    }

    protected function urgent(): Attribute
    {
        return Attribute::get(fn () => $this->tier===Tier::Paid && $this->hits>1);
    }

    public function isClosed(): bool
    {
        return $this->closed_by!==null;
    }

    public function summary(string $prefix = '#'): string
    {
        if ($this->isClosed()) return $prefix.$this->id.' closed by '.$this->closed_by;
        return $prefix.$this->id.' '.$this->slug;
    }

    public function close(string $by): void
    {
        $this->closed_by = $by;
        $this->hits = $this->hits + 1;
        $this->save();
        $this->log('closed');
    }

    public function claim(string $by): void
    {
        $this->closed_by ??= $by;
        $this->setAttribute('hits', 9);
        $this->save();
    }

    public function log(string $event): void
    {
        Trail::query()->create(['event'=>$event,'about'=>$this->summary(),'order_id'=>$this->id]);
    }

    // No type says that it is a relation, and it is one.
    public function trails()
    {
        return $this->hasMany(Trail::class, 'order_id')->where('event', 'closed');
    }

    public function logs(): HasMany
    {
        return $this->hasMany(Trail::class, 'order_id');
    }

    // Its key is a text in one table and a number in the other.
    public function order(): BelongsTo
    {
        return $this->belongsTo(Order::class, 'order_ref');
    }

    public function scopeSearch(Builder $query, ?string $text, int $limit = 10): Builder
    {
        if ($text!==null) $query->where('title', 'like', "%$text%");
        return $query->orderByDesc('id')->limit($limit);
    }

    public function scopeNoisy(Builder $query): void
    {
        $query->where(fn (Builder $any) => $any->where('hits', '>', 1)->orWhere('tier', Tier::Free));
    }

    public function scopeLogged(Builder $query, string $event): Builder
    {
        return $query->noisy()->whereHas('logs', fn (Builder $logs) => $logs->where('event', $event))->latest('id');
    }

    public function history(): int
    {
        return $this->trails()->count();
    }
}
