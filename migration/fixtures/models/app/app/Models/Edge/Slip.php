<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Slip extends Model
{
    protected $table = 'slips';
    protected $fillable = ['name'];
    public $timestamps = false;
}
