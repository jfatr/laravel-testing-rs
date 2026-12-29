<?php
namespace App\Models\Edge;

use App\Casts\SoftUnitCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AEarly extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>SoftUnitCast::class];
}
