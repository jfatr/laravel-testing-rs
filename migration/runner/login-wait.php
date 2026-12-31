<?php
declare(strict_types=1);

// Laravel makes a login that fails, and each step of a password reset, last 200 ms, so that their time does not say
// whether the user exists. Each such case would wait. Sleep and Timebox call usleep() without a namespace, and PHP looks
// for it first in theirs: only the wait goes, after what Sleep::fake() and Sleep::preventStraySleeping() do with it.
namespace Illuminate\Support;

if (!function_exists('Illuminate\Support\usleep')) {
    function usleep(int $microseconds): void
    {
        foreach (debug_backtrace(DEBUG_BACKTRACE_IGNORE_ARGS,12) as $at) {
            $class = $at['class'] ?? '';
            if ($class==='' || $class===Sleep::class || $class===Timebox::class && $at['function']==='usleep') continue;
            if ($class===Timebox::class) { $timed = true; continue; }
            // A Timebox of the application waits.
            if (isset($timed) && str_starts_with($class,'Illuminate\\Auth\\')) return;
            break;
        }
        \usleep($microseconds);
    }
}
