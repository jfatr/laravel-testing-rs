<?php
namespace App\Models\Edge;

use App\Casts\TaggedCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ATagged extends Model
{
    use HasFactory;

    protected $table = 'seams';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['label'=>TaggedCast::class];

    public function getTagAttribute(): string { return 't'.($this->attributes['kind'] ?? ''); }
}
