<?php

namespace App\Observers\Volumes;

use App\Models\Series;
use App\Models\Volumes\Labelled;
use App\Support\Code;
use App\Support\Total;
use Illuminate\Support\Carbon;

class LabelledObserver
{
    public function creating(Labelled $volume): void
    {
        $code = Code::of($volume->series, 3);
        $total = (new Total)->add('one', 1.5)->add('two', 2);
        $volume->code = $code->with($volume->name)->text();
        $volume->price = $total->sum();
        $volume->label = ['code' => $code, 'total' => $total, 'array' => $code->toArray(), 'whole' => 2.0, 'at' => Carbon::parse('2025-01-02 03:04:05', 'UTC'), 'series' => Series::query()->select('name')->first(), 'path' => 'a/b é'];
    }

    public function updating(Labelled $volume): void
    {
        $volume->label = Code::of($volume->series, $volume->id ? 9 : 0);
    }
}
