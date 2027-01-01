<?php

namespace Database\Factories\Concerns;

trait MakesCodes
{
    protected static function makeCode(): string
    {
        return strtoupper('ab').'-7';
    }

    protected function codeFor(string $name, int $times = 2): string
    {
        return str_repeat($name, $times).self::makeCode();
    }
}
