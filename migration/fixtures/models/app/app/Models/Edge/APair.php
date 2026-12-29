<?php
namespace App\Models\Edge;

use App\Casts\WovenCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class APair extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>WovenCast::class];
}
