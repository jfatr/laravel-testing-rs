<?php

namespace App\Observers;

use App\Models\Chapter;
use App\Services\PageNumbers;

class ChapterObserver
{
    public function created(Chapter $chapter): void
    {
        $chapter->updateQuietly(['pages' => app(PageNumbers::class)->next()]);
    }
}
