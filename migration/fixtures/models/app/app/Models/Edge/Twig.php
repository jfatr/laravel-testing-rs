<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Twig extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    public function mark(Twig $other): void
    {
        $other->update(['hits'=>5]);
    }
}
