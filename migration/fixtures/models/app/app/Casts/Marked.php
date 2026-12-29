<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\{Castable, CastsAttributes};

// Its cast has no name, and reads nothing.
class Marked implements Castable
{
    public static function castUsing(array $arguments): CastsAttributes
    {
        return new class implements CastsAttributes {
            public function get($model, string $key, $value, array $attributes): mixed { return $value; }
            public function set($model, string $key, $value, array $attributes): mixed { return trim($value).'!'; }
        };
    }
}
