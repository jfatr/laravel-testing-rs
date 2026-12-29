<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;
use Illuminate\Database\Eloquent\Relations\BelongsTo;

class ABag extends Model
{
    use HasFactory;

    protected $table = 'pets';
    protected $guarded = [];
    public $timestamps = false;

    public function pet(): BelongsTo { return $this->belongsTo(ZPet::class, 'slip_id'); }
}
