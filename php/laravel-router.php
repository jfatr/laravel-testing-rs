<?php
declare(strict_types=1);

// Router for a dedicated Laravel test checkout. The runner sets the working directory.
use Illuminate\Contracts\Http\Kernel;
use Illuminate\Http\Request;
use TestingBridge\{Bridge, Data};

if (PHP_SAPI !== 'cli-server' || getenv('APP_ENV') !== 'testing' || !getenv('LARAVEL_TEST_EFFECTS')) {
    throw new RuntimeException('Run from laravel-testing-rs only');
}
$root = getcwd();
require $root.'/vendor/autoload.php';
require_once __DIR__.'/src/Bridge.php';
require_once __DIR__.'/src/Data.php';
$app = require $root.'/bootstrap/app.php';
if ($app->configurationIsCached()) {
    throw new RuntimeException('Use an isolated test checkout without cached config');
}
$app->booted(static function () use ($app) {
    Bridge::install($app);
});
$kernel = $app->make(Kernel::class);
$request = Request::capture();
if (Data::asks()) {
    // The data of a test is made by the application itself, with its factories.
    $app->instance('request', $request);
    $kernel->bootstrap();
    Data::answer(getenv('LARAVEL_TEST_DATA') ?: $root.'/tests/mobile-data.php');
    return;
}
$response = $kernel->handle($request);
$response->send();
$kernel->terminate($request, $response);
