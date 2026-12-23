<?php

namespace App\Jobs;

/** The Rust application gives it a name of its own, which isn't its class. */
class ExportAccount extends AccountJob
{
    public function __construct(public int $id) {}

    public function handle(): void {}
}
