<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\ParallelTesting;

// The controller of one suite run: php run.php QUEUE BINARY...
// It prepares one database per worker, then starts the pools.
require_once __DIR__.'/suite.php';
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
foreach (Suite::config()['ini'] as $name=>$value) array_push($ini,'-d',"$name=$value");
$runs = [];
foreach (array_slice($argv,2) as $path) {
    // With a pipelined build, pool.php checks each binary once it is published.
    if (getenv('UNIT_BUILD_QUEUE')!==$queue && (!is_file($path) || !is_executable($path))) throw new \RuntimeException("Invalid binary: $path");
    $runs[] = $path;
}
if (!chdir($root)) throw new \RuntimeException('Cannot enter the application');
require $root.'/vendor/autoload.php';
$app = require $root.'/bootstrap/app.php';
if ($app->configurationIsCached()) throw new \RuntimeException('Use an uncached testing checkout');
$app->make(Kernel::class)->bootstrap();
if (!$app->environment('testing') || config('database.connections.'.config('database.default').'.database')!==$config['database'] ||
    config('database.connections.'.config('database.default').'.url')) {
    throw new \RuntimeException('Refusing unexpected database configuration');
}
putenv("UNIT_SUITE_QUEUE=$queue");
$note = static fn(string $what)=>fwrite(STDERR,sprintf("START %6.2f %s\n",microtime(true)-$_SERVER['REQUEST_TIME_FLOAT'],$what));
$note('application booted');
$files = json_decode(file_get_contents("$queue/files"),true,flags:JSON_THROW_ON_ERROR);
Suite::hook('boot')?->__invoke($app,$files);
$note('template ready');
$_SERVER['LARAVEL_PARALLEL_TESTING'] = 1;
// The worker checks Laravel's parallel token before it fakes a disk.
putenv('UNIT_OCTANE_DISKS=token');
$parallel = Suite::hook('prepare')!==null && Suite::config()['parallel_prepare'];
$prepare = Suite::hook('prepare') ?? static function (int $token): void {
    ParallelTesting::resolveTokenUsing(static fn()=>$token);
    ParallelTesting::callSetUpProcessCallbacks();
};
$children = [];
$status = 0;
try {
    for ($i=0;$i<$pools;++$i) {
        // Each pool needs only its own range of databases. Prepare the next
        // range while the previous pool already runs.
        prepareTokens($app,$prepare,range($i*$width+1,($i+1)*$width),$parallel);
        $note("databases of pool $i");
        gc_collect_cycles();
        gc_mem_caches();
        // Keep each pool's output contiguous for the result reader.
        $log = $pools===1 ? null : tmpfile();
        if ($log===false) throw new \RuntimeException('Cannot buffer pool output');
        $process = proc_open([
            PHP_BINARY,'-d','memory_limit='.$config['memory'],'-d','opcache.enable_cli=1','-d','opcache.memory_consumption=384',
            '-d','opcache.max_accelerated_files=32531','-d','disable_functions='.ltrim(ini_get('disable_functions').',sys_get_temp_dir',','),
            ...$ini,
            __DIR__.'/pool.php',(string)$width,(string)($width*$i),$queue,...$runs,
        ],$log ? [1=>$log,2=>$log] : [],$pipes);
        if (!$process) throw new \RuntimeException('Cannot start a worker pool');
        $children[] = [$process,$log];
    }
    Suite::dropOldDatabases($app);
} finally {
    foreach ($children as [$process,$log]) {
        if (proc_close($process)!==0) $status = 1;
        if ($log) {
            rewind($log);
            stream_copy_to_stream($log,STDERR);
            fclose($log);
        }
    }
}
exit($status);

// With parallel_prepare, the project's own prepare hook copies each worker's databases at the same
// time, one child process per token. Otherwise they stay in order: an application may lock its
// database while it prepares.
// The parent closes its connections first, so no child shares a socket that it would close on exit.
function prepareTokens(\Illuminate\Foundation\Application $app, \Closure $prepare, array $tokens, bool $parallel): void
{
    foreach (array_keys($app['db']->getConnections()) as $name) $app['db']->purge($name);
    if (!$parallel || count($tokens)===1 || !function_exists('pcntl_fork')) {
        foreach ($tokens as $token) $prepare($token);
        return;
    }
    $children = [];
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
        $children[] = $pid;
    }
    $failed = false;
    foreach ($children as $pid) {
        pcntl_waitpid($pid,$status);
        $failed = $failed || !pcntl_wifexited($status) || pcntl_wexitstatus($status)!==0;
    }
    if ($failed) throw new \RuntimeException('Cannot prepare the worker databases');
}
