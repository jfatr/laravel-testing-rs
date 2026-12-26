<?php
declare(strict_types=1);

namespace PestRustUnit;

// With a time limit, the process of a slot, or the one that its case has of its own, writes which case it
// runs and since when. The pool reads it: a process that hangs cannot stop itself. Null: no case runs.
function caseClock(?string $case): void
{
    $file = getenv('UNIT_CASE_CLOCK');
    if (!$file) return;
    // In one step, so that the pool never reads half of it.
    file_put_contents("$file.new",$case===null ? '' : $case.' '.getmypid().' '.hrtime(true));
    rename("$file.new",$file);
}

// The case of this file and its process, when it has run for longer than $seconds.
function lateCase(string $file, float $seconds): ?array
{
    $words = explode(' ',(string)@file_get_contents($file));
    if (count($words)!==3 || hrtime(true)-(int)$words[2]<$seconds*1e9) return null;
    return [$words[0],(int)$words[1]];
}
