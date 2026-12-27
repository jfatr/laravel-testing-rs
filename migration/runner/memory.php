<?php
declare(strict_types=1);

namespace PestRustUnit;

// $most: the most cases between two collections, whose applications can hold connections.
function collectBetweenCases(int $most): void
{
    static $cases = 0;
    static $kept = null;
    $kept ??= memory_get_usage();
    if (++$cases<$most && memory_get_usage()-$kept<64<<20) return;
    gc_collect_cycles();
    gc_mem_caches();
    $cases = 0;
    $kept = memory_get_usage();
}

// PHP stops a case to look for unreachable cycles whenever enough objects could be in one. While a case
// runs nearly all of them are still in use: its application is. So the runner collects between cases, and
// PHP does during one only when it holds much memory. [ini] zend.enable_gc keeps PHP's own way.
function pauseCollector(): void
{
    if (!isset(Suite::config()['ini']['zend.enable_gc'])) gc_disable();
}

// Before each step of a case.
function collectWhenFull(): void
{
    static $most = null;
    if ($most===null) {
        $limit = ini_parse_quantity((string)ini_get('memory_limit'));
        $most = $limit>0 ? intdiv($limit,2) : 256<<20;
    }
    if (memory_get_usage()>$most && !gc_enabled() && !isset(Suite::config()['ini']['zend.enable_gc'])) gc_enable();
}
