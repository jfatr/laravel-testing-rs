<?php
namespace App\Observers;

use App\Models\Edge\Rock;
use App\Models\Trail;

// Rock has no SoftDeletes: Laravel registers forceDeleting and forceDeleted, and never says them.
class RockObserver
{
    public function deleted(Rock $rock): void
    {
        Trail::query()->create(['event'=>'deleted','about'=>'x','order_id'=>$rock->id]);
    }

    public function forceDeleting(Rock $rock): void
    {
        Trail::query()->create(['event'=>'forcing','about'=>'x','order_id'=>$rock->id]);
    }

    public function forceDeleted(Rock $rock): void
    {
        Trail::query()->create(['event'=>'forced','about'=>'x','order_id'=>$rock->id]);
    }
}
