<?php
namespace App\Models\Edge;

use App\Casts\KeptCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class AShout extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['kind'=>KeptCast::class];

    public function setLabelAttribute(?string $label): void { $this->attributes['label'] = strtoupper((string)$label); }
}
