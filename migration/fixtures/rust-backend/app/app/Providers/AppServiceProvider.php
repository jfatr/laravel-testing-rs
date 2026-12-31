<?php

namespace App\Providers;

use App\Services\Greeter;
use App\Services\LoudGreeter;
use App\Services\Sealer;
use Illuminate\Support\ServiceProvider;

class AppServiceProvider extends ServiceProvider
{
    public function register(): void
    {
        $this->app->bind(Greeter::class, LoudGreeter::class);
        // One that only the container knows how to make.
        $this->app->bind(Sealer::class, fn () => new class extends Sealer
        {
            public function seal(string $name): string
            {
                return 'waxed '.$name;
            }
        });
    }
}
