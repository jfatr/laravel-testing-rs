<?php
namespace App\Models\Edge;

use App\Casts\{SoftUnitCast, SumCast};
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ATwice extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['shape'=>SumCast::class, 'label'=>SoftUnitCast::class];
}
