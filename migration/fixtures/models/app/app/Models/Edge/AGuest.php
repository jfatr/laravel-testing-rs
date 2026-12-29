<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AGuest extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;

    public function pet(): \Illuminate\Database\Eloquent\Relations\BelongsTo { return $this->belongsTo(ZPet::class, 'pet_id'); }
}
