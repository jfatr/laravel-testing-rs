<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Leaf extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    public function remove(): void
    {
        $this->delete();
    }
}
