<?php
declare(strict_types=1);

namespace App\Fz;

final class Temp
{
    public int $reads = 0;
    public int $f { get { ++$this->reads; return $this->c * 2; } set => $this->c = intdiv($value, 2); }
    public string $name = 'temp' { set(string $value) => strtoupper($value); }
    public function __construct(public int $c = 1) {}
}
