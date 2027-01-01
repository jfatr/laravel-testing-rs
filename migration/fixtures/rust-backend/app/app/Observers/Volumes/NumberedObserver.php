<?php

namespace App\Observers\Volumes;

use App\Exceptions\NoSeries;
use App\Models\Volumes\Numbered;
use App\Services\CodeWriter;
use App\Services\SeriesNumbers;

class NumberedObserver
{
    private array $seen = [];

    public function __construct(private CodeWriter $writer) {}

    public function creating(Numbered $volume): void
    {
        $this->seen[] = $volume->name;
        $volume->number = app(SeriesNumbers::class)->next('all');
        try {
            $volume->code = $this->writer->joined('+')->code($volume->series);
        } catch (NoSeries $error) {
            $volume->code = $error->getMessage();
        }
        $volume->log = implode(',', $this->seen);
    }
}
