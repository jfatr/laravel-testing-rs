<?php
namespace App\Fz;

class Svc
{
    public function pair(int $a, int $b): array { return [$a, $b]; }
    public int $total = 0;
    public function retry(int $n, callable $f): void { $f(); }
    public function double(int $n): void { $this->total = $n * 2; }
    public static function repeat(int $n, callable $f): void { $f(); }
    public function __call($method, $args) { $args[1](); }
}
