<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Configured extends Model
{
    use HasFactory;
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;
}
