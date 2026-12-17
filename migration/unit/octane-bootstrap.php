<?php
declare(strict_types=1);

use Laravel\Octane\ApplicationFactory;
use Laravel\Octane\FrankenPhp\FrankenPhpClient;
use Laravel\Octane\Worker;

// Use only a disposable testing application. No HTTP listener is started.
$root = getenv('UNIT_LARAVEL_ROOT');
if (!$root || !is_file($root.'/bootstrap/app.php')) {
    throw new RuntimeException('Set UNIT_LARAVEL_ROOT to a Laravel test application');
}
require $root.'/vendor/autoload.php';
$worker = new Worker(new ApplicationFactory($root), new FrankenPhpClient());
$worker->boot();
if (!$worker->application()->environment('testing')) throw new RuntimeException('Expected testing environment');
$path = getenv('UNIT_OCTANE_CONTEXT');
$context=$path ? require $path : null;
if (getenv('UNIT_POOL')==='1' && getenv('UNIT_PROJECT')==='isolated' && $context) {
    return [$worker,$context,null,static fn()=>true];
}
return [$worker,$context];
