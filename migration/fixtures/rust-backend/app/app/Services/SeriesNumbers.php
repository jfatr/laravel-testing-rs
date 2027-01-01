<?php

namespace App\Services;

use App\Models\Series;
use Illuminate\Support\Facades\DB;

class SeriesNumbers
{
    public function next(string $name): int
    {
        return DB::transaction(function () use ($name): int {
            $series = Series::query()->lockForUpdate()->firstOrCreate(['name' => $name], ['next' => 1]);
            $number = (int) $series->next;
            $series->increment('next');

            return $number;
        });
    }
}
