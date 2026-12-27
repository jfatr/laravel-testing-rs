<?php
declare(strict_types=1);

// The active marker is owned by the Rust lease. Never derive a path from a request.
$slot = getenv('LARAVEL_TEST_SLOT');
if (PHP_SAPI !== 'cli-server' || getenv('APP_ENV') !== 'testing' || !$slot) {
    throw new RuntimeException('Expected an isolated PHP worker');
}
$active = @file_get_contents($slot.'/active');
if (!$active || $active !== ($_SERVER['HTTP_X_LARAVEL_TEST_CASE'] ?? null)) {
    http_response_code(409);
    exit('Inactive test case');
}
$casePath = $slot.'/'.$active;
putenv('LARAVEL_TEST_EFFECTS='.$casePath.'/effects.jsonl');
if (extension_loaded('session')) {
    session_save_path($casePath);
}
require getenv('LARAVEL_TEST_ROUTER');
