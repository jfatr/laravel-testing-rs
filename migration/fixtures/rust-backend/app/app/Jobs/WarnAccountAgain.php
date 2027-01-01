<?php

namespace App\Jobs;

class WarnAccountAgain extends WarnAccount
{
    protected function says(): string
    {
        return 'warned again';
    }
}
