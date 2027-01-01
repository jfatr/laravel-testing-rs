<?php

namespace App\Support;

class BusyTeller
{
    private string $name;

    public function __construct(string $name)
    {
        $this->name = strtoupper($name);
    }

    public function name(): string
    {
        return $this->name;
    }
}
