<?php
declare(strict_types=1);

namespace PestRustUnit;

require_once __DIR__.'/clock.php';

// What the command wants to run: the binaries, their order, the durations of their cases and the test
// files. The command writes it once the tests are translated, and the mark after the rest.
function planned(string $queue): array
{
    $start = hrtime(true);
    while (!is_file("$queue/planned")) {
        if (abandoned()) throw new \RuntimeException('The command of this run has ended');
        if (is_file("$queue/prepare.failed")) throw new \RuntimeException('The worker databases were not prepared');
        // `suite watch` leaves it here for minutes.
        usleep(hrtime(true)-$start<2_000_000_000 ? 1000 : 5000);
    }
    $plan = [];
    foreach (['binaries','order','priorities','files'] as $part) {
        $plan[$part] = json_decode(file_get_contents("$queue/$part"),true,flags:JSON_THROW_ON_ERROR);
    }
    // With a pipelined build, readyBatches checks each binary once it is published.
    if (getenv('UNIT_BUILD_QUEUE')!==$queue) foreach ($plan['binaries'] as $path) {
        if (!is_file($path) || !is_executable($path)) throw new \RuntimeException("Invalid binary: $path");
    }
    return $plan;
}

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
