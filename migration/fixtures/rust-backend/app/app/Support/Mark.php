<?php

namespace App\Support;

use App\Enums\Feature;

abstract class Mark
{
    public const SIGN = '#';

    public function __construct(protected string $name, public readonly Feature $feature = Feature::Labels) {}

    abstract protected function sign(): string;

    public function __toString(): string
    {
        return $this->sign().$this->name;
    }
}
