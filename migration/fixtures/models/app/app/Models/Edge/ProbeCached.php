<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Model;

class ProbeCached extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected function name(): Attribute
    {
        return Attribute::make(get: fn (string $value) => $value, set: fn (string $value) => strtolower($value))->shouldCache();
    }
}
