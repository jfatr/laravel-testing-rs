<?php
declare(strict_types=1);

// The application in PHP for a browser test whose data is written in Rust. Run from the application's folder:
//
//   php browser-server.php
//
// starts PHP's own web server on a free port, with this file as its router, and ends it when its input closes. The
// environment names the database of the case (DB_DATABASE) and its folder (LARAVEL_TEST_LANE), where state.json says who
// is signed in and what time it is.

if (PHP_SAPI !== 'cli-server') {
    if (getenv('APP_ENV') !== 'testing' || !is_dir((string) getenv('LARAVEL_TEST_LANE'))) {
        fwrite(STDERR, "Run by `cargo laravel-test browser` only\n");
        exit(2);
    }
    $server = proc_open([PHP_BINARY, '-d', 'opcache.enable_cli=1', '-d', 'opcache.validate_timestamps=1', '-d', 'opcache.revalidate_freq=0', '-S', '127.0.0.1:0', '-t', getcwd().'/public', __FILE__],
        [0 => ['file', '/dev/null', 'r'], 1 => STDERR, 2 => STDERR], $pipes);
    if (!$server) exit(1);
    // The other end is the process of the tests: it closes when that one ends, however it does.
    stream_set_blocking(STDIN, false);
    while (proc_get_status($server)['running']) {
        $read = [STDIN];
        $write = $except = null;
        if (@stream_select($read, $write, $except, 1) && fread(STDIN, 1024) === '' && feof(STDIN)) break;
    }
    proc_terminate($server, 9);
    exit;
}

$path = rawurldecode((string) parse_url($_SERVER['REQUEST_URI'], PHP_URL_PATH));
if ($path === '/__laravel_test_idle') {
    echo 'idle';
    return;
}
$root = (string) getcwd();
// PHP's server changes to its document root.
if (basename($root) === 'public' && is_file(dirname($root).'/artisan')) $root = dirname($root);
$file = realpath($root.'/public'.$path);
if ($file !== false && is_file($file) && str_starts_with($file, realpath($root.'/public').'/') && !str_ends_with($file, '.php')) return false;

chdir($root);
$_SERVER['SCRIPT_NAME'] = '/index.php';
$_SERVER['SCRIPT_FILENAME'] = $root.'/public/index.php';
unset($_SERVER['PATH_INFO']);
require $root.'/vendor/autoload.php';
(static function (string $root): void {
    $lane = (string) getenv('LARAVEL_TEST_LANE');
    $state = is_file("$lane/state.json") ? json_decode((string) file_get_contents("$lane/state.json"), true, flags: JSON_THROW_ON_ERROR) : [];
    if (isset($state['now'])) Illuminate\Support\Carbon::setTestNow(Illuminate\Support\Carbon::createFromTimestamp($state['now']));
    $app = require $root.'/bootstrap/app.php';
    if ($app->configurationIsCached()) throw new RuntimeException('The application has a cached configuration: php artisan config:clear');
    $user = $state['user'] ?? null;
    $app->booted(static function () use ($app, $lane, $user, $state): void {
        if ($app->environment() !== 'testing') throw new RuntimeException('Expected the testing environment');
        $config = $app->make('config');
        if (isset($state['now'])) Illuminate\Support\Carbon::setTestNow(Illuminate\Support\Carbon::createFromTimestamp($state['now'], $config->get('app.timezone')));
        // Every request is a process of its own here, and what the array drivers keep would end with it.
        if ($config->get('session.driver') === 'array') $config->set('session.driver', 'file');
        if ($config->get('session.driver') === 'file') {
            if (!is_dir("$lane/sessions")) @mkdir("$lane/sessions", 0o777, true);
            $config->set('session.files', "$lane/sessions");
        }
        $store = $config->get('cache.default');
        if ($config->get("cache.stores.$store.driver") === 'array') {
            $config->set("cache.stores.$store", ['driver' => 'file', 'path' => "$lane/cache"]);
        }
        $app->make('events')->listen(Illuminate\Log\Events\MessageLogged::class, static function ($event) use ($lane): void {
            if (!in_array($event->level, ['error', 'critical', 'alert', 'emergency'], true)) return;
            $error = $event->context['exception'] ?? null;
            file_put_contents("$lane/errors.log", strtr($error instanceof Throwable ? $error::class.': '.$error->getMessage() : $event->message, "\r\n", '  ')."\n", FILE_APPEND | LOCK_EX);
        });
        if ($user === null) return;
        // actingAs(): until the page signs out, or signs somebody else in.
        [$class, $key] = $user;
        $out = "$lane/signed-out";
        if (is_file($out)) return;
        $app->make('events')->listen([Illuminate\Auth\Events\Logout::class, Illuminate\Auth\Events\Login::class], static fn () => touch($out));
        $model = $class::query()->find($key);
        if ($model) $app->make('auth')->guard()->setUser($model);
    });
    $request = Illuminate\Http\Request::capture();
    $kernel = $app->make(Illuminate\Contracts\Http\Kernel::class);
    $response = $kernel->handle($request);
    $response->send();
    $kernel->terminate($request, $response);
})($root);
