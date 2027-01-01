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
// A request of the test itself: Laravel answers those in the console, which has no CSRF token to ask for.
if (isset($_SERVER['HTTP_X_LARAVEL_TEST'])) {
    unset($_SERVER['HTTP_X_LARAVEL_TEST']);
    $_ENV['APP_RUNNING_IN_CONSOLE'] = $_SERVER['APP_RUNNING_IN_CONSOLE'] = 'true';
}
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
        // The URLs of the application are of the origin that the browser asks.
        if (isset($_SERVER['HTTP_HOST'])) {
            $origin = 'http://'.$_SERVER['HTTP_HOST'];
            $config->set('app.url', $origin);
            $url = $app->make('url');
            foreach (['useOrigin', 'useAssetOrigin'] as $use) if (method_exists($url, $use)) $url->$use($origin);
        }
        foreach ($state['config'] ?? [] as $key => $value) $config->set($key, $value);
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
        if ($state['hears'] ?? false) $app->make('events')->listen(Illuminate\Foundation\Http\Events\RequestHandled::class, static function ($event) use ($lane): void {
            file_put_contents("$lane/handled.log", json_encode([$event->request->method(), $event->request->server('REQUEST_URI'), $event->response->getStatusCode()], JSON_THROW_ON_ERROR | JSON_INVALID_UTF8_SUBSTITUTE)."\n", FILE_APPEND | LOCK_EX);
        });
        foreach ($state['disks'] ?? [] as $disk => $given) {
            $files = Illuminate\Support\Facades\Storage::createLocalDriver(['root' => $given['root'], 'throw' => $config->get("filesystems.disks.$disk.throw", false)]);
            $files->buildTemporaryUrlsUsing(static fn (string $path, DateTimeInterface $expires): string => isset($given['urls'])
                ? strtr($given['urls'], ['{path}' => $path])
                : Illuminate\Support\Facades\URL::to($path.'?expiration='.$expires->getTimestamp()));
            Illuminate\Support\Facades\Storage::set($disk, $files);
        }
        foreach ($state['fakes'] ?? [] as $facade => $how) {
            $class = "Illuminate\\Support\\Facades\\$facade";
            if ($how['except']) $class::fakeExcept($how['classes']);
            else $class::fake(...($how['classes'] ? [$how['classes']] : []));
        }
        $ask = static function (int $port, array $what): array {
            $socket = stream_socket_client("tcp://127.0.0.1:$port", $code, $why, 5) ?: throw new RuntimeException("The test doesn't answer: $why");
            stream_set_timeout($socket, 30);
            fwrite($socket, json_encode($what, JSON_THROW_ON_ERROR | JSON_INVALID_UTF8_SUBSTITUTE)."\n");
            $answer = json_decode((string) stream_get_contents($socket), true, flags: JSON_THROW_ON_ERROR);
            if (isset($answer['failed'])) throw new Illuminate\Http\Client\ConnectionException($answer['failed']);
            if (isset($answer['error'])) throw new RuntimeException($answer['error']);
            $headers = [];
            foreach ($answer['headers'] as [$name, $value]) $headers[$name][] = $value;
            return [$answer, $headers];
        };
        // The routes that the test gives the application: its closures answer them.
        foreach ($state['routes']['routes'] ?? [] as $index => [$method, $uri, $wheres]) {
            Illuminate\Support\Facades\Route::match([$method], $uri, static function (Illuminate\Http\Request $request) use ($ask, $state, $index) {
                [$answer, $headers] = $ask($state['routes']['port'], ['route' => $index, 'method' => $request->method(), 'target' => $request->getRequestUri(),
                    'host' => $request->getHttpHost(), 'parameters' => (object) $request->route()->originalParameters()]);
                return new Illuminate\Http\Response(base64_decode($answer['body']), $answer['status'], $headers);
            })->where($wheres);
        }
        // The test answers what the application asks of others, and keeps it.
        if (isset($state['http'])) Illuminate\Support\Facades\Http::fake(static function ($request) use ($ask, $state) {
            $headers = [];
            foreach ($request->headers() as $name => $values) foreach ($values as $value) $headers[] = [(string) $name, $value];
            [$answer, $headers] = $ask($state['http'], ['method' => $request->method(), 'url' => $request->url(), 'headers' => $headers, 'body' => base64_encode($request->body())]);
            return Illuminate\Support\Facades\Http::response(base64_decode($answer['body']), $answer['status'], $headers);
        });
        if ($user === null) return;
        // actingAs(): until the page signs out, or signs somebody else in.
        [$class, $key, $turn] = $user;
        $out = "$lane/signed-out-$turn";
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
    // What the test translates after this request is in its language.
    file_put_contents("$lane/locale", $app->getLocale());
    $fakes = $state['fakes'] ?? [];
    if (!$fakes) return;
    // What the fakes caught, for the assertions of the test.
    $plain = static function (mixed $value, int $depth = 0) use (&$plain): mixed {
        if (is_string($value)) return mb_check_encoding($value, 'UTF-8') ? $value : ['__bytes' => base64_encode($value)];
        if ($value === null || is_scalar($value)) return $value;
        if ($value instanceof Illuminate\Database\Eloquent\Model) return ['__model' => [$value::class, $value->getKey()]];
        if ($value instanceof UnitEnum) return $value instanceof BackedEnum ? $value->value : $value->name;
        if ($value instanceof DateTimeInterface) return $value->format('Y-m-d H:i:s');
        if ($depth > 5 || $value instanceof Closure || is_resource($value)) return null;
        if ($value instanceof Illuminate\Support\Collection) $value = $value->all();
        if (is_array($value)) return array_map(static fn ($item) => $plain($item, $depth + 1), $value);
        $properties = [];
        foreach ((array) $value as $name => $item) $properties[substr((string) $name, (int) strrpos("\0".$name, "\0"))] = $plain($item, $depth + 1);
        if ($depth === 0) {
            // What the test may ask of it, answered by its own code.
            if (method_exists($value, 'uniqueId')) try { $properties['uniqueId()'] = $plain($value->uniqueId(), 1); } catch (Throwable) {}
            foreach (['to', 'cc', 'bcc'] as $field) if ($value instanceof Illuminate\Mail\Mailable) $properties['has'.ucfirst($field).'()'] = array_column($value->$field, 'address');
        }
        return ['__object' => [$value::class, (object) $properties]];
    };
    $lines = '';
    $caught = static function (string $facade, object $what, string $how, array $with = [], ?array $to = null) use (&$lines, $plain): void {
        $lines .= json_encode(['facade' => $facade, 'class' => $what::class, 'how' => $how, 'with' => $with, 'to' => $to, 'object' => $plain($what)], JSON_THROW_ON_ERROR | JSON_PRESERVE_ZERO_FRACTION)."\n";
    };
    $chain = static fn (object $job): array => array_map(static fn ($next) => (is_string($next) ? unserialize($next) : $next)::class, $job->chained ?? []);
    if (isset($fakes['Mail'])) {
        $fake = $app->make('mail.manager');
        foreach ((fn () => $this->mailables)->call($fake) as $mail) $caught('Mail', $mail, 'sent');
        foreach ((fn () => $this->queuedMailables)->call($fake) as $mail) $caught('Mail', $mail, 'queued');
    }
    if (isset($fakes['Notification'])) {
        $fake = $app->make(Illuminate\Notifications\ChannelManager::class);
        foreach ($fake->sentNotifications() as $keys) foreach ($keys as $classes) foreach ($classes as $sent) foreach ($sent as $one) {
            // Laravel's fake tells them apart by these two: two users may have one address.
            $to = $one['notifiable'];
            $caught('Notification', $one['notification'], 'sent', to: [$to::class, $plain($to->getKey())]);
        }
    }
    if (isset($fakes['Queue'])) foreach ($app->make('queue')->pushedJobs() as $pushed) foreach ($pushed as $one) {
        if (is_object($one['job'])) $caught('Queue', $one['job'], 'queued', $chain($one['job']));
    }
    if (isset($fakes['Bus'])) {
        $fake = $app->make(Illuminate\Contracts\Bus\Dispatcher::class);
        foreach (['commands' => 'queued', 'commandsSync' => 'sync', 'commandsAfterResponse' => 'after'] as $kept => $how) {
            foreach ((fn () => $this->$kept)->call($fake) as $jobs) foreach ($jobs as $job) $caught('Bus', $job, $how, $chain($job));
        }
    }
    if ($lines !== '') file_put_contents("$lane/caught.log", $lines, FILE_APPEND | LOCK_EX);
})($root);
