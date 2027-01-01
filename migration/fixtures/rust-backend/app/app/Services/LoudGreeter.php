<?php

namespace App\Services;

class LoudGreeter extends Greeter
{
    public function greet(string $name): string
    {
        return 'HI '.$name;
    }
}
