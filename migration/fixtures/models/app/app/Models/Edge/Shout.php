<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Factories\HasFactory;
use Illuminate\Database\Eloquent\Model;

class Shout extends Model
{
    use HasFactory;
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function setAttribute($key, $value)
    {
        return parent::setAttribute($key, $key==='code' && is_string($value) ? strtoupper($value) : $value);
    }
}
