<?php

namespace TestingBridge;

use Illuminate\Support\Facades\ParallelTesting;
use Illuminate\Support\ServiceProvider;
use Illuminate\Testing\ParallelTesting as Manager;
use RuntimeException;

// Each slot owns a fresh database and a serial Octane worker. The slot lasts
// longer than the PHP process when Octane recycles after max_requests.
final class WorkerSetup extends ServiceProvider
{
    public function register(): void
    {
        if (!$this->app->runningInConsole()) {
            $this->app->singleton(Manager::class, fn ($app) => new Manager($app));
        }
    }

    public function boot(): void
    {
        $slot = getenv('LAB_SLOT');
        $token = getenv('TEST_TOKEN');
        if (!$this->app->environment('testing') || !$slot || !is_dir($slot)
            || !$token || $token !== (string) ((int) basename($slot) + 1)) {
            throw new RuntimeException('Invalid logical worker identity');
        }
        $_SERVER['LARAVEL_PARALLEL_TESTING'] = '1';
        $_SERVER['TEST_TOKEN'] = $token;
        ParallelTesting::resolveTokenUsing(static fn () => $token);
    }

    public static function begin(string $id): void
    {
        $_SERVER['LARAVEL_PARALLEL_TESTING'] = '1';
        ParallelTesting::callSetUpTestCaseCallbacks((object) ['id' => $id]);
    }
}
