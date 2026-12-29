<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It stores the kind of the row beside the value.
class KindCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return $value.'/'.($attributes['kind'] ?? '-'); }
}
