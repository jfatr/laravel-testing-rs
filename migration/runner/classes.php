<?php
declare(strict_types=1);

namespace PestRustUnit;

// `suite watch`: the pool that waits for the next run loads the classes of the packages that the cases of
// the last ones loaded, and every slot inherits them. Only those of vendor: the application changes.

// At the end of a slot: what it loaded, by name, for the next pool.
function rememberClasses(string $folder): void
{
    $vendor = Suite::config()['root'].'/vendor/';
    $names = [];
    foreach ([...get_declared_classes(),...get_declared_interfaces(),...get_declared_traits()] as $name) {
        if (str_contains($name,'@anonymous')) continue;
        $file = (string)(new \ReflectionClass($name))->getFileName();
        // What eval() declares, such as a mock, has the file that calls it, and more.
        if (str_starts_with($file,$vendor) && !str_contains($file,"eval()'d")) $names[] = $name;
    }
    $new = $folder.'/'.getmypid();
    if (@file_put_contents("$new.tmp",implode("\n",$names))) rename("$new.tmp","$new.new");
}

function loadClasses(string $folder): void
{
    $names = [];
    foreach (glob("$folder/*.new") as $path) {
        $names += array_fill_keys(file($path,FILE_IGNORE_NEW_LINES),true);
        @unlink($path);
    }
    // The slots inherited those of before, so the list also has them.
    if ($names) file_put_contents("$folder/classes",implode("\n",array_keys($names)));
    foreach (@file("$folder/classes",FILE_IGNORE_NEW_LINES) ?: [] as $name) {
        try {
            class_exists($name);
        } catch (\Throwable) {
            // The cases load it, or not, as if it were not here.
        }
    }
}

// Whether a file that this process loaded has changed since it started, also in a package. Not the
// runner's own, which the command writes just before.
function loadedBefore(float $started): bool
{
    clearstatcache();
    $own = dirname(__DIR__).'/';
    return array_any(get_included_files(),static fn($file)=>!str_starts_with($file,$own) && (int)@filemtime($file)>=(int)$started);
}
