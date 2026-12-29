<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Pen extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    public function finish(): void
    {
        $this->update(['hits'=>1]);
        Journal::query()->create(['text'=>'finished']);
    }
}
