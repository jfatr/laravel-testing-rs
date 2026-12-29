<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Door extends Model
{
    public $timestamps = false;
    protected $fillable = ['label'];
}
