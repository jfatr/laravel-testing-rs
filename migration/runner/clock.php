<?php
declare(strict_types=1);

namespace PestRustUnit;

// The process of a slot, or the one that its case has of its own, writes which case it runs and since when.
// The pool reads it: a process that hangs cannot stop itself, nor say what it ran when a signal ends it.
// Null: no case runs.
function caseClock(?string $case): void
{
    $file = getenv('UNIT_CASE_CLOCK');
    if (!$file) return;
    $state = $case===null ? '' : $case.' '.getmypid().' '.hrtime(true);
    // Without a time limit the pool reads it only once this process has ended.
    if (!getenv('UNIT_CASE_TIMEOUT')) {
        file_put_contents($file,$state);
        return;
    }
    // In one step, so that the pool never reads half of it.
    file_put_contents("$file.new",$state);
    rename("$file.new",$file);
}

// Ends the process of this file's case, and returns the case, when it has run for longer than $seconds.
function endLateCase(string $file, float $seconds): ?string
{
    $clock = (string)@file_get_contents($file);
    $words = explode(' ',$clock);
    if (count($words)!==3 || hrtime(true)-(int)$words[2]<$seconds*1e9) return null;
    $pid = (int)$words[1];
    // The case can end now, and its process serve the next one: stop it before the last look.
    posix_kill($pid,SIGSTOP);
    if ((string)@file_get_contents($file)!==$clock) {
        posix_kill($pid,SIGCONT);
        return null;
    }
    unlink($file);
    endProcess($pid);
    return $words[0];
}

// Ends a process and those below it: one that the case forked has its handles, and with them its permit.
function endProcess(int $pid): void
{
    posix_kill($pid,SIGSTOP);
    $below = [];
    // Linux images often have no ps, and macOS has no /proc.
    foreach (glob('/proc/[0-9]*/stat') as $path) {
        $stat = (string)@file_get_contents($path);
        // The name of the program, in parentheses, can have any character.
        if (sscanf(substr($stat,(int)strrpos($stat,')')+1),' %c %d',$state,$parent)===2) $below[$parent][] = (int)basename(dirname($path));
    }
    if (!$below) foreach (explode("\n",(string)shell_exec('ps -A -o pid= -o ppid= 2>/dev/null')) as $line) {
        if (sscanf($line,'%d %d',$child,$parent)===2) $below[$parent][] = $child;
    }
    for ($all = [$pid]; $all; ) {
        $one = array_pop($all);
        array_push($all,...($below[$one] ?? []));
        posix_kill($one,SIGKILL);
    }
}

// `cargo laravel-test` can die without a chance to stop its run: nobody would read these results. It holds a
// lock for as long as it lives, on a file that goes away with the run.
function abandoned(): bool
{
    static $lock = null;
    $path = getenv('UNIT_SUITE_ALIVE');
    if (!$path) return false;
    $lock ??= @fopen($path,'re');
    return !$lock || flock($lock,LOCK_SH|LOCK_NB);
}

// Whether the process that started this one, as it was at the first call, has ended.
function orphaned(): bool
{
    static $parent = null;
    $parent ??= posix_getppid();
    return posix_getppid()!==$parent;
}
