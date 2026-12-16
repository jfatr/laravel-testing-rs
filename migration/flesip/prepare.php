<?php
declare(strict_types=1);

require getcwd().'/vendor/autoload.php';
$app=require getcwd().'/bootstrap/app.php';
$app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// Propagate uncaught fixture failures to the runner, including child processes.
// Laravel's console handler can render an exception and still exit successfully.
restore_exception_handler();
require __DIR__.'/guard.php';
Tests\Support\TestDatabasePreparation::prepareOnce();
echo "Prepared isolated Flesip schema and reference data\n";
require __DIR__.'/helpers.php';
