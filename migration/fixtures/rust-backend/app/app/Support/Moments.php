<?php

namespace App\Support;

use Illuminate\Support\Carbon;

class Moments
{
    public function all(): array
    {
        return ['first' => Carbon::parse('2025-01-02 03:04:05')];
    }
}
