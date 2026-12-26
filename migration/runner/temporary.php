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

// PHP's is the clock and nothing else: two workers that ask in the same microsecond get the same name. The
// longest cases of a file begin at once in several workers, and Pest runs a file in one process. Here each
// worker takes the microseconds of its own number.
if (!function_exists('uniqid')) {
    function uniqid(string $prefix = '', bool $more_entropy = false): string
    {
        static $last = null;
        $worker = (int)getenv('TEST_TOKEN')%64;
        do {
            [$fraction,$seconds] = explode(' ',microtime());
            $now = [(int)$seconds,(int)round($fraction*1e6)];
        } while ($now[1]%64!==$worker || $now===$last);
        $last = $now;
        return $prefix.sprintf('%08x%05x',...$now).($more_entropy ? sprintf('%.8F',random_int(0,999_999_999)/1e8) : '');
    }
}
