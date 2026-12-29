<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Model;

class Halved extends Model
{
    protected $table = 'thirds';
    protected $guarded = [];
    public $timestamps = false;

    public function setAttribute($key, $value)
    {
        if ($key==='copy' && is_string($value)) $value = trim($value);
        return parent::setAttribute($key, $key==='code' && is_string($value) ? strtoupper($value) : $value);
    }
}
