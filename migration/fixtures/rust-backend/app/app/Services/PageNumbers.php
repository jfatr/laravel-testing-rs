<?php

namespace App\Services;

use App\Models\Chapter;

class PageNumbers
{
    public function next(): int
    {
        return Chapter::query()->count() + 6;
    }
}
