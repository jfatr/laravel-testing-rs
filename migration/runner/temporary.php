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
