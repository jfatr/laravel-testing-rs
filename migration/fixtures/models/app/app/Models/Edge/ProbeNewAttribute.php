<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Model;

class ProbeNewAttribute extends Model
{
    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected function name(): Attribute
    {
        return new Attribute(set: fn (string $value) => trim($value));
    }
}
