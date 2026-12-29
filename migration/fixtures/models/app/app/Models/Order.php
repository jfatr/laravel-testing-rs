<?php
namespace App\Models;

use App\Observers\OrderObserver;
use Illuminate\Database\Eloquent\Attributes\ObservedBy;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\{BelongsTo, BelongsToMany, HasMany};
use Illuminate\Database\Eloquent\SoftDeletes;

// Everything that its events do leaves rows, and most of them in `trails`, in the order in which it happens.
#[ObservedBy(OrderObserver::class)]
class Order extends Model
{
    use HasFactory, SoftDeletes;

    protected $guarded = [];

    protected static function booted(): void
    {
        static::updated(static function (Order $order): void {
            if ($order->wasChanged('state')) Trail::query()->create(['event'=>'state','about'=>$order->getOriginal('state').' to '.$order->state,'order_id'=>$order->id]);
        });
        static::deleting(static function (Order $order): void {
            if ($order->isForceDeleting()) {
                $order->lines()->delete();
                $order->tags()->detach();
                return;
            }
            foreach ($order->lines as $line) $line->update(['note'=>'of a deleted order']);
            $order->children->each->delete();
        });
        static::restored(fn (Order $order) => $order->children()->withTrashed()->get()->each(fn (Order $child) => $child->restore()));
        static::forceDeleted(static function (Order $order): void {
            Trail::query()->create(['event'=>'gone','about'=>$order->state,'order_id'=>$order->id]);
        });
    }

    public function user(): BelongsTo
    {
        return $this->belongsTo(User::class);
    }

    public function lines(): HasMany
    {
        return $this->hasMany(OrderLine::class);
    }

    public function sortedLines(): HasMany
    {
        return $this->hasMany(OrderLine::class)->orderByDesc('note');
    }

    public function parent(): BelongsTo
    {
        return $this->belongsTo(self::class);
    }

    public function children(): HasMany
    {
        return $this->hasMany(self::class, 'parent_id');
    }

    public function tags(): BelongsToMany
    {
        return $this->belongsToMany(Tag::class)->withPivot('rank');
    }

    // What the observer of its lines calls.
    public function count(): void
    {
        $this->total_lines = $this->lines()->count();
        $this->save();
    }

    public function countChildren(): void
    {
        Trail::query()->create(['event'=>'children','about'=>'x','order_id'=>$this->children()->withTrashed(true)->count()]);
    }

    // PHP keeps the rows of the first loop, and a query would not find them.
    public function deleteChildren(): void
    {
        foreach ($this->children as $child) $child->delete();
        foreach ($this->children as $child) Trail::query()->create(['event'=>'child','about'=>'x','order_id'=>$child->id]);
    }
}
