<?php
namespace App\Models\Edge;

use App\Casts\SumCast;
use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class ASum extends Model
{
    use HasFactory;

    protected $table = 'owners';
    protected $guarded = [];
    public $timestamps = false;
    protected $casts = ['shape'=>SumCast::class];

    public function setAttribute($key, $value)
    {
        $trimmed = ['label','kind'];

        return parent::setAttribute($key, in_array($key, $trimmed, true) && is_string($value) ? trim($value) : $value);
    }
}
