<?php

declare(strict_types=1);

use App\Enums\Plan;
use App\Models\User;

/* A block, 'with' a quote. */
return [
    'a' => 1, // one
    5 => 'five',
    "it's # no // comment /* here */",
    'user' => User::class, # another
    'plan' => Plan::class,
    'std' => \stdClass::class,
    'n' => -2.5,
    'deep' => ['x' => [true, null, 'a'.'b']],
    '7' => "tab\t",
];
