<?php
namespace App\Models\Edge;

use App\Models\Trail;
use Illuminate\Database\Eloquent\{Model, SoftDeletes};
use Illuminate\Support\Facades\{Cache, Log};

// Methods whose turns, deletes and side effects are PHP's.
class Chore extends Model
{
    use SoftDeletes;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function turns(): void
    {
        foreach (Chore::query()->where('copy', 'chore')->orderBy('id')->get() as $one) {
            foreach (['a', 'b'] as $word) {
                if ($one->name === $word) continue 2;
                if ($one->code === $word) continue;
                Trail::query()->create(['event'=>'turn','about'=>$word,'order_id'=>$one->id]);
            }
            $one->update(['size'=>9]);
        }
    }

    public function purge(): void
    {
        Chore::query()->whereIn('name', ['gone', 'here'])->forceDelete();
    }

    public function purgeTrashed(): void
    {
        Chore::query()->onlyTrashed()->where('copy', 'chore')->forceDelete();
    }

    public function forget(): void
    {
        Cache::forget('chores');
        Log::info('forgotten');
        $this->update(['size'=>1]);
    }

    public function hold(): void
    {
        $one = Chore::query()->where('name', 'held')->lockForUpdate()->first();
        $one?->update(['size'=>3]);
    }
}
