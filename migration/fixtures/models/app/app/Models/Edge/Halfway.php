<?php
namespace App\Models\Edge;

use Illuminate\Database\Eloquent\Casts\Attribute;
use Illuminate\Database\Eloquent\Model;

// What it shows settles, and what it stores does not: 'aabb' leaves 'ab', and 'ab' nothing.
class Halfway extends Model
{
    private const DOT = 'ab';

    protected $table = 'probes';
    protected $guarded = [];
    public $timestamps = false;

    protected function code(): Attribute
    {
        return Attribute::make(get: fn (?string $value) => strtoupper((string) $value), set: fn (string $value) => str_replace(self::DOT, '', $value));
    }
}
