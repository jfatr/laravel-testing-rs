<?php

namespace App\Services;

class Sealer
{
    public function seal(string $name): string
    {
        return 'sealed '.$name;
    }
}
