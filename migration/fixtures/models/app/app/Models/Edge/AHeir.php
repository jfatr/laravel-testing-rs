<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AHeir extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
}
