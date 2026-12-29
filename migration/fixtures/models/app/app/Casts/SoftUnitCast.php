<?php
namespace App\Casts;

use App\Values\Units;
use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It does with a kind that is not there yet too.
class SoftUnitCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return number_format((float)$value, Units::decimals($attributes['kind'] ?? 'euro'), '.', ''); }
}
