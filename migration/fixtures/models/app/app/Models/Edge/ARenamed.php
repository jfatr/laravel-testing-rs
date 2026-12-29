<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ARenamed extends Model
{
    use HasFactory;

    protected $table = 'renamed';
    protected $guarded = [];
    public $timestamps = false;
}
