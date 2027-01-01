<?php

namespace App\Services;

use Illuminate\Support\Facades\Artisan;

/** It leaves its work to a command. */
class Renamer
{
    public function rename(int $id, string $name): bool
    {
        return Artisan::call('accounts:rename', ['id' => $id, 'name' => $name]) === 0;
    }
}
