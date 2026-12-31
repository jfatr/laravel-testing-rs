<?php

namespace App\Services;

use App\Models\Shelf;
use Illuminate\Contracts\Auth\Factory as Auth;

/** What the container gives to the observer of the shelves, with what it gives to this one. */
class ShelfNames
{
    public function __construct(private readonly ShelfOwners $owners, private readonly Auth $auth) {}

    public function named(Shelf $shelf): string
    {
        return $this->owned($shelf->name, $this->auth->guard()->id());
    }

    private function owned(string $name, mixed $id): string
    {
        return str_replace('@', $this->owners->of($id), $name);
    }
}
