<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;
use Illuminate\Support\Facades\ParallelTesting;

// The controller of one suite run: php run.php QUEUE
// It prepares one database per worker, then starts the pools. The command can start it before it knows
// what will run: the pools wait for the plan, the files that it leaves in the queue.
require_once __DIR__.'/suite.php';
require_once __DIR__.'/crash.php';
require_once __DIR__.'/clock.php';
require_once __DIR__.'/ready.php';
$config = Suite::config();
$root = $config['root'];
if ($argc!==2 || !is_dir($argv[1]) || getenv('APP_ENV')!=='testing' || getenv('DB_DATABASE')!==$config['database'] ||
    getenv('DATABASE_URL') || getenv('DB_URL') || getenv('TEST_TOKEN') || getenv('LARAVEL_PARALLEL_TESTING') ||
    !is_file($root.'/bootstrap/app.php')) {
    throw new \RuntimeException('Expected run.php QUEUE in an isolated testing environment');
}
$queue = $argv[1];
$workers = $config['workers'];
$pools = $config['pools'];
if ($workers<1 || $workers>64 || $pools<1 || $workers%$pools!==0) throw new \InvalidArgumentException('Invalid worker or pool count');
$width = intdiv($workers,$pools);
$ini = [];
foreach (Suite::config()['ini']+crashSettings(PHP_VERSION) as $name=>$value) array_push($ini,'-d',"$name=$value");
if (!chdir($root)) throw new \RuntimeException('Cannot enter the application');
putenv("UNIT_SUITE_QUEUE=$queue");
// The worker checks Laravel's parallel token before it fakes a disk.
putenv('UNIT_OCTANE_DISKS=token');
$children = [];
$pool = ['-d','memory_limit='.$config['memory'],'-d','opcache.enable_cli=1','-d','opcache.memory_consumption=384',
    '-d','opcache.max_accelerated_files=32531','-d','disable_functions='.ltrim(ini_get('disable_functions').',sys_get_temp_dir',','),
    ...$ini,__DIR__.'/pool.php'];
putenv('UNIT_POOL_COMMAND='.json_encode($pool,JSON_THROW_ON_ERROR));
$start = static function () use (&$children,$pool,$pools,$width,$queue): void {
    for ($i=0;$i<$pools;++$i) {
        $process = proc_open([PHP_BINARY,...$pool,(string)$width,(string)($width*$i),$queue],[],$pipes);
        if (!$process) throw new \RuntimeException('Cannot start a worker pool');
        $children[] = $process;
    }
};
$status = 0;
try {
    try {
        // The pools boot at the same time as this process, and wait for its mark before anything else. Hooks
        // can change what the application boots from: with them, the pools start after the template.
        if (($config['hooks'] ?? null)===null) $start();
        require $root.'/vendor/autoload.php';
        $app = require $root.'/bootstrap/app.php';
        if ($app->configurationIsCached()) throw new \RuntimeException('Use an uncached testing checkout');
        $app->make(Kernel::class)->bootstrap();
        if (!$app->environment('testing') || config('database.connections.'.config('database.default').'.database')!==$config['database'] ||
            config('database.connections.'.config('database.default').'.url')) {
            throw new \RuntimeException('Refusing unexpected database configuration');
        }
        $note = static fn(string $what)=>fwrite(STDERR,sprintf("START %6.2f %s\n",microtime(true)-$_SERVER['REQUEST_TIME_FLOAT'],$what));
        $note('application booted');
        if ($boot = Suite::hook('boot')) $boot($app,planned($queue)['files']);
        $template = Suite::config()['template']!==null;
        // An application can read its database as it boots: pools that booted before the template was built
        // start again.
        if ($template) Suite::buildTemplate($app,static function () use (&$children): void {
            foreach ($children as $process) proc_terminate($process,SIGKILL);
            foreach ($children as $process) proc_close($process);
            $children = [];
        });
        $note('template ready');
        $_SERVER['LARAVEL_PARALLEL_TESTING'] = 1;
        // Copies of [template] lock nothing of the application: they are always made at the same time.
        $parallel = Suite::hook('prepare')!==null ? Suite::config()['parallel_prepare'] : $template;
        $prepare = Suite::hook('prepare') ?? ($template ? static fn(int $token) => Suite::copyTemplate($app,$token) : static function (int $token): void {
            ParallelTesting::resolveTokenUsing(static fn()=>$token);
            ParallelTesting::callSetUpProcessCallbacks();
        });
        // The databases are prepared while the pools boot. Each slot starts once its own
        // database is ready: run.php writes token-N, with what the prepare hook changed
        // in the environment, and pool.php hands that slot out from then on.
        $environment = getenv();
        if (!$children) $start();
        touch("$queue/pools");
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
