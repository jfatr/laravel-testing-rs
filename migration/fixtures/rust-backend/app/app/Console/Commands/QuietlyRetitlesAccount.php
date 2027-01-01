<?php

namespace App\Console\Commands;

use Symfony\Component\Console\Attribute\AsCommand;

#[AsCommand('accounts:quietly-retitle', hidden: true)]
class QuietlyRetitlesAccount extends RetitlesAccount
{
    protected $signature = 'accounts:quietly-retitle {id} {name}';
}
