<?php
namespace App\Casts;

use App\Enums\Tier;
use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It stores the tier of the row beside the value, and stops at one that is none.
class TierCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return $value.'-'.Tier::from($attributes['kind'])->name; }
}
