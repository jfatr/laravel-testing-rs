<?php

namespace App\Enums;

/** It shares a case and a method with Plan, and answers another thing. */
enum Seat: string
{
    case Team = 'team';

    public function allows(string $ability): string
    {
        return "a seat to {$ability}";
    }

    /** Plan has one too, which its own methods call. */
    public function module(): string
    {
        return 'seats';
    }
}
