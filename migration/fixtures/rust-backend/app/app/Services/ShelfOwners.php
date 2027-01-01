<?php

namespace App\Services;

class ShelfOwners
{
    public function of(mixed $id): string
    {
        return $id === null ? 'nobody' : "user $id";
    }
}
