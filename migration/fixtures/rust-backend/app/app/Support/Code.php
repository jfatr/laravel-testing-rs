<?php

namespace App\Support;

/** What a volume is called. */
final readonly class Code
{
    public function __construct(public string $series, public int $number, public ?string $suffix = null) {}

    public static function of(?string $series, int $number): self
    {
        return new self($series ?? 'A', $number);
    }

    public function with(string $suffix): self
    {
        return new self($this->series, $this->number, $suffix);
    }

    public function text(): string
    {
        return sprintf('%s-%04d%s', $this->series, $this->number, $this->suffix === null ? '' : "/{$this->suffix}");
    }

    public function toArray(): array
    {
        return get_object_vars($this);
    }
}
