<?php

namespace App\Enums\Archive;

/** Of the same name as App\Enums\Plan, which the tests import. */
enum Plan: string
{
    case Free = 'was_free';
    case Team = 'was_team';
}
