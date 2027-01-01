<?php

namespace App\Observers;

use App\Models\Errand;
use App\Services\ErrandMoods;

class ErrandObserver
{
    public function __construct(private readonly ErrandMoods $moods) {}

    public function saving(Errand $errand): void
    {
        $before = $errand->exists ? $this->moods->told($errand->getOriginal('status')) : 'nothing';
        $errand->log = $before.' > '.$this->moods->told($errand->status).', '.($errand->mood()?->value ?? 'none');
    }

    /** Only what stays as a deleted row says so. */
    public function deleting(Errand $errand): void
    {
        if ($errand->isForceDeleting()) {
            Errand::query()->whereKeyNot($errand->id)->update(['log' => 'the other one is gone']);

            return;
        }
        $errand->log = 'deleted';
        $errand->saveQuietly();
    }
}
