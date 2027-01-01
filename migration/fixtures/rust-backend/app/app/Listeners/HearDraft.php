<?php

namespace App\Listeners;

use App\Models\Draft;

/** What the tests give to the events of a draft. */
class HearDraft
{
    public function handle(Draft $draft): ?bool
    {
        return null;
    }
}
