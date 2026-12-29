<?php
namespace App\Models\Edge;

use App\Casts\TierCast;
use App\Enums\Tier;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ATag extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['kind'=>Tier::class, 'label'=>TierCast::class];
}
