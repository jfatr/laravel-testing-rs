<?php
declare(strict_types=1);

namespace App\Fz;

class Box implements HasLabel
{
    public static int $made = 0;
    public ?Box $next = null;
    public array $items = [];

    public function __construct(public int $n = 0, public string $tag = 'box') { ++self::$made; }

    public static function make(int $n = 1, string $tag = 'made', int ...$items): static
    {
        $box = new static($n, $tag);
        $box->items = array_values($items);
        return $box;
    }

    public function add(int $by = 1): static { $this->n = ($this->n + $by) % 1000; return $this; }
    public function label(): string { return $this->tag . ':' . $this->n; }
    public function maybe(bool $yes): ?Box { return $yes ? $this : null; }
    public function link(?Box $next): static { $this->next = $next; return $this; }
    public function push(int ...$items): int { $this->items = array_slice([...$this->items, ...$items], 0, 9); return count($this->items); }
    public function total(): int { return $this->n + array_sum($this->items); }
    // What these write must reach the variable of the caller, on every path.
    public function bump(int &$n, int $by = 1): bool { $n += $by; return $n % 2 === 0; }
    public function take(array &$items): ?int { return array_shift($items); }
    public static function swap(mixed &$a, mixed &$b): void { [$a, $b] = [$b, $a]; }
    public function fail(string $why = 'broken'): never { throw new Oops($why, $this->n); }
    public function check(int $n): int { return $n > 5 ? throw new Oops("too big: $n") : $n * 2; }
    public function each(callable $fn): array { $out = []; foreach ($this->items as $i => $item) $out[] = $fn($item, $i); return $out; }
    public function call(callable $fn, mixed ...$args): mixed { return $fn(...$args); }
    public function count(int $n): \Generator { for ($i = 0; $i < $n; ++$i) { $got = yield "k$i" => $i * $this->n; if ($got) $this->n += $got; } return $this->n; }
    public function __clone() { $this->tag .= "'"; }
}
