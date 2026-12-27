<?php
// Invoked exactly once per newly provisioned slot, never on an Octane recycle.
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\{DB, ParallelTesting};

if (getenv('APP_ENV') !== 'testing' || getenv('LAB_R8') !== '1' || PHP_SAPI !== 'cli') {
    exit(2);
}
require __DIR__.'/vendor/autoload.php';
$app = require __DIR__.'/bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();
$database = DB::connection('central')->getDatabaseName();
assertCentral(getenv('LAB_PREFIX'));
ParallelTesting::callSetUpProcessCallbacks();
if (!is_file(getenv('LAB_SLOT').'/prepared')) {
    ParallelTesting::callSetUpTestDatabaseCallbacks($database);
}
assertCentral(getenv('LAB_PREFIX'));
