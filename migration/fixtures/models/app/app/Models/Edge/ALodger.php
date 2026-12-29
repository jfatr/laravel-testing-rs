<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ALodger extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;

    public function home(): \Illuminate\Database\Eloquent\Relations\BelongsTo { return $this->belongsTo(ARenamed::class, 'shape', 'refresh'); }
}
