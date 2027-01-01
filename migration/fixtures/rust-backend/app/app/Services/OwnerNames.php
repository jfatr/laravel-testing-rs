<?php

namespace App\Services;

class OwnerNames
{
    public function named(string $name): string
    {
        return 'plain '.$name;
    }
}
