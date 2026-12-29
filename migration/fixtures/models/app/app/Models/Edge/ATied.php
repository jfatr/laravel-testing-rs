<?php
namespace App\Models\Edge;

use App\Casts\TiedCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class ATied extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>TiedCast::class];

    public function pet(): BelongsTo { return $this->belongsTo(ZPet::class, 'pet_id'); }
}
