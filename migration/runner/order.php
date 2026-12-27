<?php
declare(strict_types=1);

namespace PestRustUnit;

// What a case can owe to the cases before it: the order in its worker, which the run writes down, and the
// numbers that PHP draws, which come from the seed of the run, the test file and the case, whatever else runs.
function beginCase(string $case, string $directory): void
{
    static $file = null;
    $batch = basename($directory);
    // One file per worker. Its processes follow one another, and each line goes in one write. Without
    // it, on a full disk, the case runs all the same.
    $file ??= @fopen(getenv('UNIT_SUITE_QUEUE').'/ran-'.getenv('UNIT_OCTANE_SLOT'),'ae') ?: false;
    if ($file) @fwrite($file,getmypid()." $batch $case ".(int)(microtime(true)*1000)."\n");
    $seed = getenv('UNIT_SUITE_SEED');
    if ($seed!==false && $seed!=='') {
        [$source,$name] = Suite::identity($case,$directory);
        mt_srand(crc32("$seed\0$source\0$name"));
    }
}
