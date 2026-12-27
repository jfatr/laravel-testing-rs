<?php
namespace App\Fz;

class Setter
{
    public function __construct(mixed &$a, int $b) { $a = $b; }
    public static function put(mixed &$a, int $b): void { $a = $b; }
}
