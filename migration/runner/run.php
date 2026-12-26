<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\ParallelTesting;

// The controller of one suite run: php run.php QUEUE BINARY...
// It prepares one database per worker, then starts the pools.
require_once __DIR__.'/suite.php';
require_once __DIR__.'/crash.php';
require_once __DIR__.'/clock.php';
$config = Suite::config();
$root = $config['root'];
if ($argc<3 || !is_dir($argv[1]) || getenv('APP_ENV')!=='testing' || getenv('DB_DATABASE')!==$config['database'] ||
    getenv('DATABASE_URL') || getenv('DB_URL') || getenv('TEST_TOKEN') || getenv('LARAVEL_PARALLEL_TESTING') ||
    !is_file($root.'/bootstrap/app.php')) {
    throw new \RuntimeException('Expected run.php QUEUE BINARY... in an isolated testing environment');
}
$queue = $argv[1];
$workers = $config['workers'];
$pools = $config['pools'];
if ($workers<1 || $workers>64 || $pools<1 || $workers%$pools!==0) throw new \InvalidArgumentException('Invalid worker or pool count');
$width = intdiv($workers,$pools);
$ini = [];
foreach (Suite::config()['ini']+crashSettings(PHP_VERSION) as $name=>$value) array_push($ini,'-d',"$name=$value");
$runs = [];
foreach (array_slice($argv,2) as $path) {
    // With a pipelined build, pool.php checks each binary once it is published.
    if (getenv('UNIT_BUILD_QUEUE')!==$queue && (!is_file($path) || !is_executable($path))) throw new \RuntimeException("Invalid binary: $path");
    $runs[] = $path;
}
if (!chdir($root)) throw new \RuntimeException('Cannot enter the application');
require $root.'/vendor/autoload.php';
if (!class_exists(\Laravel\Octane\Worker::class))
    throw new \RuntimeException('The runner keeps the application booted with laravel/octane, which is not installed: composer require --dev laravel/octane. `suite doctor` checks the rest');
$app = require $root.'/bootstrap/app.php';
if ($app->configurationIsCached()) throw new \RuntimeException('Use an uncached testing checkout');
$app->make(Kernel::class)->bootstrap();
$default = config('database.default');
$connection = config("database.connections.$default");
$refuse = static fn(string $why)=>throw new \RuntimeException("$why. The cases would not use the databases of the suite, so nothing ran");
if (!$app->environment('testing')) $refuse('The application runs with APP_ENV='.$app->environment().' and not testing');
if (!is_array($connection)) $refuse("The database connection \"$default\" is not in config/database.php");
if (!empty($connection['url'])) $refuse("The connection \"$default\" takes its database from a URL: set DB_URL and DATABASE_URL to an empty value in phpunit.xml or in [env]");
if (!Suite::names((string)($connection['database'] ?? ''),$config['database']))
    $refuse("The connection \"$default\" uses the database \"".($connection['database'] ?? '').'", and `database` in laravel-testing.toml is "'.$config['database'].'", which the application gets in DB_DATABASE');
putenv("UNIT_SUITE_QUEUE=$queue");
$note = static fn(string $what)=>fwrite(STDERR,sprintf("START %6.2f %s\n",microtime(true)-$_SERVER['REQUEST_TIME_FLOAT'],$what));
$note('application booted');
$files = json_decode(file_get_contents("$queue/files"),true,flags:JSON_THROW_ON_ERROR);
Suite::hook('boot')?->__invoke($app,$files);
$template = Suite::config()['template']!==null;
if ($template) Suite::buildTemplate($app);
$note('template ready');
$_SERVER['LARAVEL_PARALLEL_TESTING'] = 1;
// The worker checks Laravel's parallel token before it fakes a disk.
putenv('UNIT_OCTANE_DISKS=token');
// Copies of [template] lock nothing of the application: they are always made at the same time.
$parallel = Suite::hook('prepare')!==null ? Suite::config()['parallel_prepare'] : $template;
$prepare = Suite::hook('prepare') ?? ($template ? static fn(int $token) => Suite::copyTemplate($app,$token) : static function (int $token) use ($app): void {
    Suite::createDatabases($app,$token);
    ParallelTesting::resolveTokenUsing(static fn()=>$token);
    ParallelTesting::callSetUpProcessCallbacks();
});
$children = [];
$status = 0;
// The pools boot while the databases are prepared. Each slot starts once its own
// database is ready: run.php writes token-N, with what the prepare hook changed
// in the environment, and pool.php hands that slot out from then on.
$environment = getenv();
try {
    try {
        for ($i=0;$i<$pools;++$i) {
            $process = proc_open([
                PHP_BINARY,'-d','memory_limit='.$config['memory'],'-d','opcache.enable_cli=1','-d','opcache.memory_consumption=384',
                '-d','opcache.max_accelerated_files=32531','-d','disable_functions='.ltrim(ini_get('disable_functions').',sys_get_temp_dir',','),
                ...$ini,
                __DIR__.'/pool.php',(string)$width,(string)($width*$i),$queue,...$runs,
            ],[],$pipes);
            if (!$process) throw new \RuntimeException('Cannot start a worker pool');
            $children[] = $process;
        }
        for ($i=0;$i<$pools;++$i) {
            prepareTokens($app,$prepare,range($i*$width+1,($i+1)*$width),$parallel,static function (int $token) use ($queue,$environment): void {
                $changed = array_diff_assoc(getenv(),$environment)+array_fill_keys(array_keys(array_diff_key($environment,getenv())),null);
                file_put_contents("$queue/token-$token.tmp",json_encode($changed,JSON_THROW_ON_ERROR));
                if (!rename("$queue/token-$token.tmp","$queue/token-$token")) throw new \RuntimeException('Cannot publish a worker database');
            });
            $note("databases of pool $i");
        }
    } catch (\Throwable $error) {
        // The pools stop waiting for their databases.
        touch("$queue/prepare.failed");
        throw $error;
    }
    gc_collect_cycles();
    gc_mem_caches();
    Suite::dropOldDatabases($app);
} finally {
    foreach ($children as $process) {
        if (proc_close($process)!==0) $status = 1;
    }
    // The files of the workers are of no use without their template.
    if ($connection['driver']==='sqlite' && $connection['database']!==':memory:') {
        $path = $connection['database'];
        // As SQLite's connector of Laravel finds a relative path.
        foreach ($path[0]==='/' ? [$path] : [$path,$app->basePath($path)] as $file)
            for ($i=1;$i<=$workers;++$i) TemplateCopies::removeSqlite(Suite::workerDatabase($file,$i));
    }
}
exit($status);

// With parallel_prepare or [template], each worker's databases are copied at the same
// time, one child process per token. Otherwise they stay in order: an application may lock its
// database while it prepares.
// The parent closes its connections first, so no child shares a socket that it would close on exit.
function prepareTokens(\Illuminate\Foundation\Application $app, \Closure $prepare, array $tokens, bool $parallel, \Closure $ready): void
{
    foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    if (!$parallel || count($tokens)===1 || !function_exists('pcntl_fork')) {
        foreach ($tokens as $token) {
            if (abandoned()) throw new \RuntimeException('The command of this run has ended');
            $prepare($token);
            $ready($token);
        }
        return;
    }
    $children = [];
    if (abandoned()) throw new \RuntimeException('The command of this run has ended');
    foreach ($tokens as $token) {
        $pid = pcntl_fork();
        if ($pid===-1) throw new \RuntimeException('Cannot fork to prepare a database');
        if ($pid===0) {
            try {
                $prepare($token);
                $code = 0;
            } catch (\Throwable $error) {
                fwrite(STDERR,"Preparing worker $token: $error\n");
                $code = 1;
            }
            exit($code);
        }
        $children[$token] = $pid;
    }
    $failed = false;
    // Each slot starts when its own databases are ready, as when they are prepared in order.
    foreach ($children as $token=>$pid) {
        pcntl_waitpid($pid,$status);
        if (pcntl_wifexited($status) && pcntl_wexitstatus($status)===0) $ready($token);
        else $failed = true;
    }
    if ($failed) throw new \RuntimeException('Cannot prepare the worker databases');
}
