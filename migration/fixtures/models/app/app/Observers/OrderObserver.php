<?php
namespace App\Observers;

use App\Models\{Order, Tag, Trail};
use Illuminate\Support\Facades\Log;

class OrderObserver
{
    public function creating(Order $order): void
    {
        if (blank($order->code)) $order->code = 'O-'.$order->state;
    }

    public function created(Order $order): void
    {
        $this->note($order, 'created');
        $tag = Tag::query()->firstOrCreate(['name'=>'new']);
        $order->tags()->attach($tag->id);
    }

    public function updated(Order $order): void
    {
        $this->note($order, 'updated');
    }

    public function saved(Order $order): void
    {
        Log::info('saved');
        if ($order->wasChanged()) $this->note($order, 'saved again');
        else $this->note($order, 'saved');
    }

    public function deleted(Order $order): void
    {
        $this->note($order, $order->trashed() ? 'soft deleted' : 'deleted');
    }

    public function restoring(Order $order): void
    {
        $this->note($order, 'restoring');
    }

    public function restored(Order $order): void
    {
        $this->note($order, 'restored');
    }

    public function forceDeleting(Order $order): void
    {
        $this->note($order, 'force deleting');
    }

    private function note(Order $order, string $event): void
    {
        Trail::query()->create(['event'=>$event,'about'=>$order->code,'order_id'=>$order->id]);
    }
}
