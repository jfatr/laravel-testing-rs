<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

// It names the connection that is the default one.
class Mark extends Model
{
    protected $connection = 'central';
    protected $guarded = [];
    public $timestamps = false;
}
