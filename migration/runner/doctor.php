<?php
declare(strict_types=1);

// What `suite doctor` asks PHP, one check per line as JSON: [passed, what, how to fix it], with null when it
// may matter and does not stop a run. From the application root, with the environment of the suite: php doctor.php DATABASE
[,$database] = $argv;
$root = getcwd();
$say = static function (?bool $passed, string $what, string $fix = ''): void { echo json_encode([$passed,$what,$fix],JSON_THROW_ON_ERROR|JSON_INVALID_UTF8_SUBSTITUTE),"\n"; };

$say(PHP_VERSION_ID>=80400,'PHP '.PHP_VERSION,'The runner needs PHP 8.4 or later, and it is the `php` on PATH');
if (PHP_VERSION_ID<80400) exit;
if (version_compare(PHP_VERSION,PHP_MINOR_VERSION===4 ? '8.4.29' : (PHP_MINOR_VERSION===5 ? '8.5.14' : '8.6.1'),'<'))
    $say(null,'a PHP that can crash when several processes fill OPcache','Update it to 8.4.29, 8.5.14, 8.6.1 or later when you can');
$missing = array_values(array_filter(['pcntl','posix','sockets','tokenizer','dom'],static fn($name)=>!extension_loaded($name)));
$say(!$missing,'extensions pcntl, posix, sockets, tokenizer and dom','Install the PHP extensions '.implode(', ',$missing));
if (!is_file("$root/vendor/autoload.php")) {
    $say(false,'the packages of Composer','Run composer install, with the development packages');
    exit;
}
require "$root/vendor/autoload.php";
$say(class_exists(Laravel\Octane\Worker::class),'laravel/octane, which keeps the application booted','composer require --dev laravel/octane');
$say(class_exists(PhpParser\ParserFactory::class) && method_exists(PhpParser\ParserFactory::class,'createForNewestSupportedVersion'),
    'nikic/php-parser 5, which reads the tests','composer require --dev "nikic/php-parser:^5"');
$say(class_exists(Pest\TestSuite::class),'Pest','The runner asks Pest for the test case of each file, also when they are PHPUnit classes: composer require --dev pestphp/pest');
$configuration = array_find(['phpunit.xml','phpunit.dist.xml','phpunit.xml.dist'],static fn($name)=>is_file("$root/$name"));
$say($configuration!==null,$configuration ?? 'phpunit.xml','PHPUnit has no configuration in the root of the application');
$cached = array_filter(glob("$root/bootstrap/cache/*.php"),static fn($file)=>in_array(basename($file),['config.php','routes-v7.php','events.php'],true));
$say(!$cached,'no cached configuration, routes or events','php artisan optimize:clear');
if ($cached) exit;
try {
    $app = require "$root/bootstrap/app.php";
    $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
} catch (Throwable $error) {
    $say(false,'the application boots',$error->getMessage());
    exit;
}
$say($app->environment('testing'),'the application boots with APP_ENV=testing','It boots as '.$app->environment().': something sets APP_ENV over the environment');
$say((string)config('app.key')!=='','APP_KEY','Without it, sessions and cookies fail: set it in phpunit.xml or .env.testing');
$name = (string)config('database.default');
$connection = config("database.connections.$name");
if (!is_array($connection)) {
    $say(false,"the connection \"$name\"",'It is not in config/database.php');
    exit;
}
$driver = $connection['driver'] ?? '';
$say(empty($connection['url']),"the connection \"$name\" has no URL",'Its URL decides the database of every worker: set DB_URL and DATABASE_URL to an empty value in phpunit.xml');
$used = (string)($connection['database'] ?? '');
$say($used===$database || str_ends_with($used,"/$database"),"\"$name\" uses the database $database",
    "It uses \"$used\": the application must take its name from DB_DATABASE, or `database` be that one");
$extension = ['pgsql'=>'pdo_pgsql','mysql'=>'pdo_mysql','mariadb'=>'pdo_mysql','sqlite'=>'pdo_sqlite'][$driver] ?? null;
if ($extension===null || !extension_loaded($extension)) {
    $say(false,"the driver of $driver",$extension ? "Install the PHP extension $extension" : 'The runner knows PostgreSQL, MySQL, MariaDB and SQLite');
    exit;
}
if ($driver!=='sqlite') {
    try {
        // Without the database, which the first run creates.
        $server = app('db.factory')->make(['database'=>$driver==='pgsql' ? 'postgres' : '']+$connection,'doctor')->getPdo();
        $may = $driver==='pgsql' ? (bool)$server->query('select rolcreatedb or rolsuper from pg_roles where rolname = current_user')->fetchColumn() : true;
        $say($may,"$driver answers at ".($connection['host'] ?? '').':'.($connection['port'] ?? ''),'Its role cannot create databases, and each worker needs its own: alter role ... createdb');
    } catch (Throwable $error) {
        $say(false,"$driver answers at ".($connection['host'] ?? '').':'.($connection['port'] ?? ''),$error->getMessage());
    }
}
// A page with @vite fails without it.
$views = is_dir("$root/resources/views") ? new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/resources/views",FilesystemIterator::SKIP_DOTS)) : [];
foreach ($views as $file) if (str_ends_with((string)$file,'.blade.php') && preg_match('/@vite(?:ReactRefresh)?\b|Vite::/',(string)file_get_contents((string)$file))) {
    $say(is_file("$root/public/build/manifest.json") || is_file("$root/public/hot") || str_contains((string)@file_get_contents("$root/tests/TestCase.php"),'withoutVite') ? true : null,
        'the assets that the views name with @vite','If a page fails with "Vite manifest not found": npm ci && npm run build, or $this->withoutVite() in the setUp() of the tests');
    break;
}
