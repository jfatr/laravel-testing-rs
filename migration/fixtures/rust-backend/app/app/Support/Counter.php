<?php

namespace App\Support;

/** Its handle() changes a variable of who calls it, and that of a job has the same name. */
class Counter
{
    public function handle(int &$count): void
    {
        $count++;
    }
}
