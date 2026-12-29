<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

class BornCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return $value.'-'.$model->born?->year; }
}
