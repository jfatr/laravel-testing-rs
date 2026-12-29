<?php
namespace App\Models\Edge;

use App\Casts\SoftUnitCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ASeam extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>SoftUnitCast::class];
}
