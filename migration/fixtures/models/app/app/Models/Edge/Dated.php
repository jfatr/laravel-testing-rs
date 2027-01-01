<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\Builder;
use Illuminate\Database\Eloquent\Model;

// Its created_at is a column like any other, and its date keeps in the row a time that its object does not show.
class Dated extends Model
{
    public const CREATED_AT = 'published_at';
    public const UPDATED_AT = null;

    protected $table = 'dated';
    protected $guarded = [];
    protected $casts = ['due_on'=>'date','seen_on'=>'date:Y-m-d'];

    protected static function booted(): void
    {
        static::creating(function (Dated $row): void {
            if (!$row->due_on) { $row->due_on = now(); }
            $row->due_copy = $row->due_on;
            $row->seen_copy = $row->seen_on;
        });
    }

    public function scopeNewest(Builder $query): Builder
    {
        return $query->latest()->limit(1);
    }

    public function copyDay(): void
    {
        $this->update(['seen_copy'=>$this->due_on]);
    }

    public function ends(): void
    {
        $one = Dated::query()->latest()->first();
        if ($one === null) return;
        $two = Dated::query()->orderBy('id', 'DESC')->first();
        if ($two === null) return;
        $three = Dated::query()->orderByDesc('dated.name')->first();
        if ($three === null) return;
        Trail::query()->create(['event'=>$one->name,'about'=>$two->name.$three->name,'order_id'=>$this->id]);
    }
}
