<?php
declare(strict_types=1);

namespace PestRustUnit;

// Cases of one concurrency group, from the suite's [[limits]], by Rust case name.
function caseLimits(array $report): array
{
    $limits = [];
    $root = Suite::root();
    foreach (Suite::config()['limits'] as $limit) {
        foreach ($report['cases'] as $case) {
            if ($report['files'][$case['file']]['path']!==$root.'/'.$limit['file']) continue;
            $name = explode(' with data set "',$case['name'],2)[0];
            if (!$limit['tests'] || in_array($name,$limit['tests'],true)) $limits[$case['rust']] = [$limit['group'],$limit['max']];
        }
    }
    // The cases that change files in the application's folders run one after another, and so do those of the same file that
    // PHP runs whole. Another one of them waits when it writes: Suite::writing().
    $whole = array_fill_keys($report['whole'] ?? [],true);
    $alone = array_map(static fn($file)=>array_fill_keys($file['alone'] ?? [],true),$report['files']);
    foreach ($report['cases'] as $case) {
        $file = $report['files'][$case['file']];
        if (($file['writes'] ?? false) && (isset($whole[$case['rust']]) || isset($alone[$case['file']][$case['test']])))
            $limits[$case['rust']] ??= ['writes-'.hash('xxh64',$file['path']),1];
    }
    return $limits;
}

// Keep the handle alive through teardown. Kernel locks also release on a
// failed setup or an unexpected exit: "e" keeps the handle from the programs that
// the case starts, which can outlive it. All pools share the run directory.
function permit(string $directory, string $group, int $maximum)
{
    if ($maximum<1 || $maximum>64 || !preg_match('/^[a-z0-9-]+$/D',$group)) {
        throw new \InvalidArgumentException('Invalid concurrency group');
    }
    while (true) {
        for ($i=0;$i<$maximum;++$i) {
            $handle = fopen("$directory/$group-$i.lock",'ce');
            if (!$handle) throw new \RuntimeException('Cannot open concurrency lock');
            if (flock($handle,LOCK_EX|LOCK_NB,$busy)) return $handle;
            fclose($handle);
            if (!$busy) throw new \RuntimeException('Cannot lock concurrency group');
        }
        usleep(2000);
    }
}

// A process that the case forked has the handle too, and closing this one would not end the lock.
function release($permit): void
{
    flock($permit,LOCK_UN);
    fclose($permit);
}
