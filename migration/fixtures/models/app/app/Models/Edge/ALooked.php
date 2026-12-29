<?php
namespace App\Models\Edge;

use App\Casts\LookedCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ALooked extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>LookedCast::class];

    public function getKindAttribute(): string { return $this->attributes['born'] ?? null ? 'yen' : 'dinar'; }
}
