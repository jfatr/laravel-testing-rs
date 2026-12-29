<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Person extends Model
{
    public $timestamps = false;
    protected $guarded = [];
    protected $table = 'people';
}
