<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It reads the key of a parent.
class TiedCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return $value.'-'.($attributes['pet_id'] ?? 'none'); }
}
