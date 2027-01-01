<?php
declare(strict_types=1);

// The files are apart from each other, so several processes translate them with $work. The answer has its result for a file,
// or null for one that this process has to translate, because its own ended, and then the error is the one of always.
function doneApart(array $files, Closure $work): Closure
{
    $jobs = min((int)(getenv('LARAVEL_TEST_JOBS') ?: min(8,cores())),count($files));
    if ($jobs<2 || !function_exists('pcntl_fork') || !function_exists('posix_kill')) return static fn(string $path): ?array => null;
    $folder = sys_get_temp_dir().'/laravel-test-batch-'.getmypid().'-'.bin2hex(random_bytes(4));
    if (!mkdir($folder,0700)) throw new RuntimeException('Cannot create the folder of the translation');
    $result = static fn(string $path): string => $folder.'/'.hash('sha256',$path);
    // Each process takes from the largest to the smallest, so none ends long after the others.
    $sizes = array_combine($files,array_map(filesize(...),$files));
    arsort($sizes);
    $children = [];
    foreach (range(0,$jobs-1) as $job) {
        $child = pcntl_fork();
        if ($child===-1) break;
        if ($child) {
            $children[] = $child;
            continue;
        }
        try {
            foreach (array_keys($sizes) as $i=>$path) {
                if ($i%$jobs!==$job) continue;
                $whole = serialize($work($path));
                // One that the disk has no room for is not published, and the other process translates that file.
                if (@file_put_contents($result($path).'.new',$whole)===strlen($whole)) rename($result($path).'.new',$result($path));
            }
        } catch (Throwable) {
            // The process that writes the suite translates this file again, and says it.
        }
        // Nothing of this copy of the process ends here: its shutdown functions are of the other one.
        posix_kill(getmypid(),SIGKILL);
    }
    foreach ($children as $child) pcntl_waitpid($child,$status);
    register_shutdown_function(static function () use ($folder): void {
        foreach (glob("$folder/*") as $file) unlink($file);
        rmdir($folder);
    });
    return static function (string $path) use ($result): ?array {
        $file = $result($path);
        if (!is_file($file)) return null;
        $known = unserialize((string)file_get_contents($file));
        unlink($file);
        return $known;
    };
}

function cores(): int
{
    if (is_readable('/proc/cpuinfo')) return max(1,preg_match_all('/^processor\s*:/m',(string)file_get_contents('/proc/cpuinfo')));
    return PHP_OS_FAMILY==='Darwin' ? max(1,(int)shell_exec('/usr/sbin/sysctl -n hw.ncpu')) : 1;
}
