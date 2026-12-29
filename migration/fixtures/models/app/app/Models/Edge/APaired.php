<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class APaired extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;

    public function second(): \Illuminate\Database\Eloquent\Relations\BelongsTo { return $this->belongsTo(ZPet::class, 'second_id'); }
    public function pet(): \Illuminate\Database\Eloquent\Relations\BelongsTo { return $this->belongsTo(ZPet::class, 'pet_id'); }
}
