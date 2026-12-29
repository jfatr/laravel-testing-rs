<?php
namespace App\Models\Edge;

use App\Casts\{DueCast, SoftUnitCast};
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ADue extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['born'=>DueCast::class,'label'=>SoftUnitCast::class];
}
