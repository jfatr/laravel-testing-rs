<?php
namespace App\Models\Edge;

use App\Casts\BornCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ABorn extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>BornCast::class,'born'=>'datetime'];
}
