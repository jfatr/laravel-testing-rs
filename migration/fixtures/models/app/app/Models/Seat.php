<?php
namespace App\Models;

use Illuminate\Database\Eloquent\Model;

// Its key is two columns, which Eloquent does not know.
class Seat extends Model
{
    public $incrementing = false;
    public $timestamps = false;
    protected $primaryKey = null;
    protected $guarded = [];
}
