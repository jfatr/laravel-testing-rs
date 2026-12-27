<?php
namespace App\Fz;

class Probe
{
    public static function change(&$a, &$b): void { $a = 10; $b++; }
    public static function write(&$value, &$index): void { $value = 7; $index = 1; }
}
