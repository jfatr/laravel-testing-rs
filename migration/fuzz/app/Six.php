<?php
namespace App\Fz;

class Six
{
    public function run(&$r, callable $f): void { $r = $f(); }
    public static function srun(&$r, callable $f): void { $r = $f(); }
    public function bumpRun(&$r, callable $f): int { ++$r; return $f(); }
    public function setTime(&$r, int $v): void { $r = $v; }
    public function put(&$r, int $v): void { $r = $v; }
    public function size(&$r, array $a): int { return count($a); }
    public function bumpRead(&$r, array $a): int { ++$r; return $a[0]; }
    public function nestedSize(&$r, array $a): int { return count($a[0]); }
}
