<?php
namespace App\Models\Edge;

use App\Casts\KindCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class AOwner extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['shape'=>KindCast::class];

    public function pet(): BelongsTo { return $this->belongsTo(ZPet::class, 'pet_id'); }
    public function second(): BelongsTo { return $this->belongsTo(ZPet::class, 'second_id'); }
}
