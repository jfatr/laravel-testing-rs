<?php
namespace App\Fz;

class Other
{
    public function pair(int &$a, int $b): array
    {
        ++$a;
        if ($b === 42) throw new \RuntimeException;
        return [$a, $b];
    }
    public function retry(int &$n, callable $f): void { $n++; $f(); }
    public function double(int &$n): void { $n *= 2; }
    public static function repeat(int &$n, callable $f): void { $n++; $f(); }
    public function magic(int &$n, callable $f): void { $n++; $f(); }
    public function both(int &$a, int &$b): void { $a = 10; ++$b; }
    public function set(mixed &$a, int $b): void { $a = $b; }
    public function many(int &...$items): void { foreach ($items as &$item) ++$item; }
}
