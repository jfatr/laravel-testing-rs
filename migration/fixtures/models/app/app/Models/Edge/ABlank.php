<?php
namespace App\Models\Edge;

use App\Casts\SoftUnitCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ABlank extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>SoftUnitCast::class];
}
