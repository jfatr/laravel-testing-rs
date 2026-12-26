<?php
declare(strict_types=1);

namespace App\Fz;

enum Suit: string implements HasLabel
{
    case Hearts = 'h';
    case Spades = 's';
    case Clubs = 'c';
    const Suit Wild = self::Clubs;

    public function label(): string { return ucfirst(strtolower($this->name)); }
    public function rank(): int { return match ($this) { self::Hearts => 3, self::Spades => 2, self::Clubs => 1 }; }
    public static function best(int $n): self { return self::cases()[abs($n) % 3]; }
}
