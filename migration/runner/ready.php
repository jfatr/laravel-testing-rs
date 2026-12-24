<?php
declare(strict_types=1);

namespace PestRustUnit;

// While the builder still compiles, yield each batch once its binary is
// verified, and null when none is ready yet. Every pool uses the same priority
// order; the atomic claim in pool.php still runs each batch exactly once.
function readyBatches(array $order, array $runs, string $queue): \Generator
{
    if (getenv('UNIT_BUILD_QUEUE')!==$queue) {
        yield from $order;
        return;
    }
    // Half an hour without a new binary, not for the whole build: a cold one on a busy machine takes longer.
    $patience = 1_800_000_000_000;
    $deadline = hrtime(true) + $patience;
    while ($order) {
        if (is_file("$queue/build.failed")) throw new \RuntimeException('Rust build failed');
        if (hrtime(true)>$deadline) throw new \RuntimeException('Timed out waiting for the Rust build');
        foreach ($order as $key=>$index) {
            $binary = $runs[$index];
            if (!is_file("$queue/".basename(dirname($binary)).'.ready')) continue;
            if (!is_file($binary) || !is_executable($binary)) throw new \RuntimeException("Invalid binary: $binary");
            unset($order[$key]);
            yield $index;
            $deadline = hrtime(true) + $patience;
        }
        if ($order) yield null;
    }
}
