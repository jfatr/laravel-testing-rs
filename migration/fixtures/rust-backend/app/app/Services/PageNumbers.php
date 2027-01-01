<?php

namespace App\Services;

use App\Models\Chapter;

/** The application has one of it for everybody, and it counts. */
class PageNumbers
{
    private int $asked = 0;

    public function next(): int
    {
        $this->asked++;

        return Chapter::query()->count() + 6;
    }
}
