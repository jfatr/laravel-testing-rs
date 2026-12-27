<?php
declare(strict_types=1);

namespace PestRustUnit;

// Before PHP 8.5 the first process that compiles a file with OPcache loses the compiler's warnings, which
// Laravel throws: a case would pass where Pest fails. A list of the files to leave out cannot be complete, as
// the code can be behind any link or outside the application. Only a project that turns OPcache on gets it.
function poolSettings(array $config): array
{
    if (PHP_VERSION_ID<80500) return $config['ini']+['opcache.enable_cli'=>'0'];
    $compiled = isset($config['compiled']) ? compiledSettings($config['compiled'],$config['root'],$config['ini']) : null;
    return ($compiled ?? [])+$config['ini'];
}

// The PHP that the cases of a short run load, compiled, in files that the next run reads: such a run ends
// before OPcache's memory, which starts empty, saves what filling it costs. Nothing is shared by the
// processes, so they cannot crash as crash.php says. Returns the settings, or null when it cannot be done.
// $ini: what the pools get besides, from [ini].
function compiledSettings(string $folder, string $root, array $ini = []): ?array
{
    // What compiled code depends on besides its file: the packages, whose files can all have one date, the
    // extensions, whose constants are in it, and what changes how it compiles.
    $extensions = array_map(static fn(string $name): string => $name.' '.phpversion($name),get_loaded_extensions());
    $settings = array_map(ini_get(...),['disable_functions','short_open_tag','zend.assertions','zend.multibyte','opcache.optimization_level']);
    // Those of OPcache change with the length of the run, and a project that sets one has no such folder.
    $ini = array_filter($ini,static fn(string $name): bool => !str_starts_with($name,'opcache.'),ARRAY_FILTER_USE_KEY);
    ksort($ini);
    $packages = @file_get_contents($root.'/vendor/composer/installed.json');
    if ($packages===false) return null;
    $name = hash('xxh128',serialize([PHP_VERSION,$extensions,$settings,$ini,$packages,$root,@fileinode($root)]));
    $compiled = "$folder/$name";
    if (!is_dir($compiled) && !@mkdir($compiled,0700,true) && !is_dir($compiled)) return null;
    $compiled = realpath($compiled);
    // PHP does not start with a folder it cannot write, nor with one whose path php.ini's syntax changes.
    // It runs what is there: nobody else may write it.
    if (!$compiled || !is_writable($compiled) || strpbrk($compiled,'"$\\;')!==false || (fileperms($compiled) & 022) ||
        (function_exists('posix_geteuid') && fileowner($compiled)!==posix_geteuid()) || !touch($compiled)) return null;
    // Two runs that start at once would delete the same.
    $lock = @fopen(dirname($compiled).'/lock','c');
    if (!$lock || !flock($lock,LOCK_EX)) return null;
    try {
        dropChanged($compiled,$root);
    } catch (\UnexpectedValueException) {
        // A folder went away meanwhile. Without this check nothing of what is compiled can be used.
        return null;
    }
    foreach (glob(dirname($compiled).'/*',GLOB_ONLYDIR) ?: [] as $other) {
        if (filemtime($other)<time()-14*86400) (new \Illuminate\Filesystem\Filesystem)->deleteDirectory($other);
    }
    fclose($lock);
    // record_warnings: what PHP says when it compiles a file, which Laravel makes an exception, is said each time.
    return ['opcache.enable'=>'1','opcache.enable_cli'=>'1','opcache.file_cache'=>$compiled,'opcache.file_cache_only'=>'1',
        'opcache.validate_timestamps'=>'1','opcache.record_warnings'=>'1','opcache.jit'=>'disable'];
}

// PHP compiles a file again when its date is another one, in seconds. A file can change and keep its date, as
// `cp -p` or an archive leave it, but not the time of its last change, which nobody sets. So what was compiled
// before that time goes, as does that of a file that is gone, such as those of a run. A folder that takes the
// name of another one brings its files as they were, but changes itself: so what is in a folder that changed
// goes too. Not for the folders that the application is in, where other things change.
function dropChanged(string $compiled, string $root): void
{
    clearstatcache();
    $around = [];
    for ($folder=realpath($root);$folder && !isset($around[$folder]);$folder=dirname($folder)) $around[$folder] = 0;
    $changedAt = static function (string $folder) use (&$changedAt,&$around): int {
        return $around[$folder] ??= max((int)@filectime($folder),$changedAt(dirname($folder)));
    };
    $files = new \RecursiveIteratorIterator(new \RecursiveDirectoryIterator($compiled,\FilesystemIterator::SKIP_DOTS),\RecursiveIteratorIterator::CHILD_FIRST);
    foreach ($files as $path=>$file) {
        if ($file->isDir()) {
            // Only when it is empty.
            @rmdir($path);
            continue;
        }
        // FOLDER/BUILD OF PHP/ABSOLUTE PATH.bin
        $source = strstr(substr($path,strlen($compiled)+1),'/');
        $source = $source && str_ends_with($source,'.bin') ? substr($source,0,-4) : '';
        $changed = $source==='' ? false : @filectime($source);
        if ($changed===false || max($changed,$changedAt(dirname($source)))>=(int)@filemtime($path)) @unlink($path);
    }
}
