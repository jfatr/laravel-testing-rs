<?php
namespace App\Models\Edge;

use App\Casts\TierCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ABadge extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>TierCast::class];
}
