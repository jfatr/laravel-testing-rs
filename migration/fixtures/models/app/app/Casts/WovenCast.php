<?php
namespace App\Casts;

use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// It writes the kind too, and the text of the label has a key of that name, which is no column.
class WovenCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed
    {
        $out = [$key=>json_encode(array_map(function ($one) { return ['born'=>$one]; }, [$value]))];
        $out['kind'] = 'w';
        return $out;
    }
}
