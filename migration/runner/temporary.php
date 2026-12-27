<?php
declare(strict_types=1);

// PHP keeps the first answer of sys_get_temp_dir() for the whole process, and a configuration
// file usually asks while the application boots. Every forked case would then share that
// directory. run.php disables the function in the pools, and PHP lets a script define it again.
if (!function_exists('sys_get_temp_dir')) {
    function sys_get_temp_dir(): string
    {
        return rtrim((string)getenv('TMPDIR'),'/') ?: '/tmp';
    }
}

// Keep PHP's seconds and microseconds format. Advance the clock by a microsecond if
// another process already used this tick. Forks inherit the same open file description,
// so each child must open the lock again, even when the prepend already called uniqid().
if (!function_exists('uniqid')) {
    function uniqid(string $prefix = '', bool $more_entropy = false): string
    {
        static $pid = null, $clock = null;
        if ($pid!==getmypid()) {
            $clock = fopen(getenv('UNIT_SUITE_QUEUE').'/uniqid','c+e');
            if (!$clock) throw new RuntimeException('Cannot open the suite clock');
            $pid = getmypid();
        }
        if (!flock($clock,LOCK_EX)) throw new RuntimeException('Cannot lock the suite clock');
        try {
            rewind($clock);
            $last = fread($clock,8);
            $now = (int)(microtime(true)*1e6);
            if ($last!=='') $now = max($now,unpack('J',$last)[1]+1);
            rewind($clock);
            if (fwrite($clock,pack('J',$now))!==8 || !fflush($clock)) throw new RuntimeException('Cannot advance the suite clock');
        } finally {
            flock($clock,LOCK_UN);
        }
        return $prefix.sprintf('%08x%05x',intdiv($now,1_000_000),$now%1_000_000).($more_entropy ? sprintf('%.8F',random_int(0,999_999_999)/1e8) : '');
    }
}

if (getenv('UNIT_USER_PREPEND') && getenv('UNIT_USER_PREPEND')!=='none') require getenv('UNIT_USER_PREPEND');
