<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\{Model, SoftDeletes};

class Binned extends Model
{
    use SoftDeletes;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;
}
