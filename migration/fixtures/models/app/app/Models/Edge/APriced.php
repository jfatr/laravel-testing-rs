<?php
namespace App\Models\Edge;

use App\Casts\SoftUnitCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class APriced extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>SoftUnitCast::class];
}
