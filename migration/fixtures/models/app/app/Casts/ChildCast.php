<?php
namespace App\Casts;

// What it reads is in its parent, and in a constant.
class ChildCast extends UnitCast
{
    private const string UNIT = 'kind';

    public function set($model, string $key, $value, array $attributes): mixed
    {
        return isset($attributes[self::UNIT]) ? parent::set($model, $key, trim($value), $attributes) : $value;
    }
}
