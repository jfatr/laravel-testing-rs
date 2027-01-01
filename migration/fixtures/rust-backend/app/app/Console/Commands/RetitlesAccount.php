<?php

namespace App\Console\Commands;

use App\Models\User;
use Illuminate\Console\Command;
use Symfony\Component\Console\Attribute\AsCommand;

#[AsCommand('accounts:retitle')]
class RetitlesAccount extends Command
{
    protected $signature = 'accounts:retitle {id} {name}';

    public function handle(): void
    {
        User::query()->findOrFail($this->argument('id'))->update(['name' => $this->argument('name')]);
    }
}
