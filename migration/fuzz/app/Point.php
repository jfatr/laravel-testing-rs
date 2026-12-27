<?php
declare(strict_types=1);

namespace App\Fz;

final readonly class Point
{
    public function __construct(public int $x = 0, public int $y = 0, public ?Point $from = null) {}
    public function moved(int $dx = 0, int $dy = 0): self { return new self($this->x + $dx, $this->y + $dy, $this); }
    public function withX(int $x): self { return clone($this, ['x' => $x]); }
}
