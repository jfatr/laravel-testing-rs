<?php

namespace App\Support;

class Drawer
{
    public function __construct(private Till $till) {}

    public function sum(array $coins): int
    {
        return $this->till->total($coins);
    }
}
