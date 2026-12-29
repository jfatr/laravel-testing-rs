<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class ProbeNamed extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected $connection = 'named';
}
