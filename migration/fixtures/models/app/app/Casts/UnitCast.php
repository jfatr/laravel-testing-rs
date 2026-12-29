<?php
namespace App\Casts;

use App\Values\Units;
use Illuminate\Contracts\Database\Eloquent\CastsAttributes;

// Another class knows the decimals of the kind of the row.
class UnitCast implements CastsAttributes
{
    public function get($model, string $key, $value, array $attributes): mixed { return $value; }
    public function set($model, string $key, $value, array $attributes): mixed { return $this->written($value, $attributes); }
    private function written(mixed $value, array $row): string
    {
        ['kind'=>$unit] = $row;

        return number_format((float)$value, Units::decimals($unit), '.', '');
    }
}
