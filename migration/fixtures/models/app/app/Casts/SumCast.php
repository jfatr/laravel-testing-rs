<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It writes the kind of the row with its own column, and reads nothing.
class SumCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }

    public function set($model, string $key, $value, array $attributes): mixed
    {
        $sum = is_array($value) ? $value : json_decode($value, true);
        $out = [$key=>$sum['cents']];
        if (array_key_exists('kind', $sum)) $out['kind'] = $this->unit($sum);

        return $out;
    }

    private function unit(array $sum): string { return $sum['kind']; }
}
