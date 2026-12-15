<?php

namespace TestingBridge;

use Illuminate\Database\Seeder;
use Illuminate\Support\Facades\{Artisan, DB, ParallelTesting};
use Illuminate\Support\ServiceProvider;
use RuntimeException;

// Standalone fixture for process, database and test-case callbacks.
final class SeedFixture extends ServiceProvider
{
    public function boot(): void
    {
        ParallelTesting::setUpProcess(static function (int $token) {
            DB::statement('CREATE TABLE worker_setup (worker_id INT PRIMARY KEY)');
            DB::table('worker_setup')->insert(['worker_id' => $token]);
        });
        ParallelTesting::setUpTestDatabase(static function (string $database, int $token) {
            if ($database !== DB::connection()->getDatabaseName()
                || (int) DB::table('worker_setup')->value('worker_id') !== $token) {
                throw new RuntimeException('Wrong database or missing process seed');
            }
            foreach (['a', 'b'] as $tenant) {
                try {
                    tenancy()->initialize($tenant);
                    self::seed(TenantSeeder::class);
                } finally {
                    tenancy()->end();
                }
            }
        });
        ParallelTesting::setUpTestCase(static function (mixed $token, $testCase): void {
            if ((int) DB::connection('central')->table('worker_setup')->value('worker_id') !== (int) $token) {
                throw new RuntimeException('Wrong worker token');
            }
            $file = getenv('LAB_SLOT').'/'.$testCase->id.'/callback';
            if (file_put_contents($file, $token."\n", FILE_APPEND | LOCK_EX) === false) {
                throw new RuntimeException('Cannot record test setup');
            }
        });
    }

    private static function seed(string $class): void
    {
        if (Artisan::call('db:seed', ['--class' => $class, '--force' => true]) !== 0) {
            throw new RuntimeException("Failed to run $class");
        }
    }
}

final class TenantSeeder extends Seeder
{
    public function run(): void
    {
        DB::statement('CREATE TABLE reference_data (id INT PRIMARY KEY)');
        DB::table('reference_data')->insert(['id' => 42]);
    }
}
