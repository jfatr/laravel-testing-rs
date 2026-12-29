<?php
namespace App\Values;

class Units
{
    public static function decimals(string $unit): int { return ['yen'=>0,'dinar'=>3][$unit] ?? 2; }
}
