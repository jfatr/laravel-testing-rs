<?php

namespace App\Services;

use App\Exceptions\NoSeries;
use App\Support\Code;

class CodeWriter
{
    private ?string $joint = null;

    public function __construct(private readonly SeriesNumbers $numbers, private string $prefix = 'V') {}

    public function joined(string $joint): static
    {
        $copy = clone $this;
        $copy->joint = $joint;

        return $copy;
    }

    public function code(?string $series): string
    {
        if ($series === null) {
            throw NoSeries::of($this->prefix);
        }

        return $this->prefix.($this->joint ?? '-').Code::of($series, $this->numbers->next($series))->text();
    }
}
