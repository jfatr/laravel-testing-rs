<?php
namespace App\Models\Edge;

use App\Casts\UnitCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AUnit extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>UnitCast::class];
}
