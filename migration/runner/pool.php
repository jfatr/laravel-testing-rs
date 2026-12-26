<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;

// One pool: php pool.php SLOTS OFFSET QUEUE
// It boots the application once and forks a child per case slot.
require_once __DIR__.'/temporary.php';
require_once __DIR__.'/functions.php';
require_once __DIR__.'/suite.php';
require_once dirname(__DIR__).'/unit/octane-task.php';
require_once __DIR__.'/dispatch.php';
require_once __DIR__.'/permits.php';
require_once __DIR__.'/ready.php';
$config = Suite::config();
$root = $config['root'];
if (PHP_SAPI!=='cli' || $argc!==4 || !ctype_digit($argv[1]) || !ctype_digit($argv[2]) || $argv[1]<1 || $argv[1]>64 ||
    getenv('APP_ENV')!=='testing' || getenv('DB_DATABASE')!==$config['database']) {
    throw new \RuntimeException('Expected pool.php SLOTS OFFSET QUEUE from run.php');
}
[$shared] = require dirname(__DIR__).'/unit/octane-bootstrap.php';
$shared->application()->make(Kernel::class)->bootstrap();
// A forked child must never share a live database connection.
foreach (array_keys($shared->application()['db']->getConnections()) as $name) $shared->application()['db']->purge($name);
Suite::$worker = $shared;
$slots = (int)$argv[1];
$offset = (int)$argv[2];
$queue = $argv[3];
// The application has booted. run.php can still end this process, until it leaves the mark.
while (!is_file("$queue/pools")) {
    if (abandoned() || is_file("$queue/prepare.failed")) throw new \RuntimeException('The worker databases were not prepared');
    usleep(1000);
}
$classes = $config['classes'] ?? null;
if ($classes!==null) {
    require_once __DIR__.'/classes.php';
    loadClasses($classes);
}
// What follows can need the tests, which the command may still be translating.
['binaries'=>$runs,'order'=>$order,'priorities'=>$priorities,'files'=>$files] = planned($queue);
// It can have waited for minutes, and a package can have changed. Then it starts again, once: the times
// of files are in seconds, and one can be of this same second.
if ($classes!==null && !getenv('UNIT_POOL_AGAIN') && loadedBefore((float)$_SERVER['REQUEST_TIME_FLOAT'])) {
    $command = json_decode((string)getenv('UNIT_POOL_COMMAND'),true,flags:JSON_THROW_ON_ERROR);
    pcntl_exec(PHP_BINARY,[...$command,...array_slice($argv,1)],['UNIT_POOL_AGAIN'=>'1']+getenv());
    throw new \RuntimeException('Cannot start the pool again');
}
$check = $order;
sort($check);
if ($check!==array_keys($runs)) throw new \RuntimeException('Invalid batch schedule');
Suite::initialize($shared->application(),$files);
Suite::rememberMissingServiceNames();
foreach (array_keys($shared->application()['db']->getConnections()) as $name) $shared->application()['db']->purge($name);
// Short: the path of a Unix socket has at most 103 bytes.
$dir = Suite::temporaryDirectory().'/u'.bin2hex(random_bytes(4));
if (!mkdir($dir,0700)) throw new \RuntimeException('Cannot create private pipe directory');
$exit = 0;
try {
    // A slot stays locked until run.php has prepared its database, so no case takes it.
    $pending = [];
    for ($i=0;$i<$slots;++$i) {
        if (!touch("$dir/$i.lock")) throw new \RuntimeException('Cannot create slot lock');
        $lock = fopen("$dir/$i.lock",'r');
        if (!$lock || !flock($lock,LOCK_EX)) throw new \RuntimeException('Cannot hold slot lock');
        $pending[$offset+$i+1] = $lock;
    }
    $poll = static function () use (&$pending,$queue): bool {
        if (is_file("$queue/prepare.failed")) throw new \RuntimeException('The worker databases were not prepared');
        foreach ($pending as $token=>$lock) {
            if (!is_file("$queue/token-$token")) continue;
            // What the prepare hook changed in its environment reaches the cases, as when the pools started after it.
            foreach (json_decode(file_get_contents("$queue/token-$token"),true,flags:JSON_THROW_ON_ERROR) as $name=>$value) {
                if ($value===null) {
                    putenv((string)$name);
                    unset($_ENV[$name],$_SERVER[$name]);
                } else {
                    putenv("$name=$value");
                    $_ENV[$name] = $_SERVER[$name] = $value;
                }
            }
            flock($lock,LOCK_UN);
            fclose($lock);
            unset($pending[$token]);
        }
        return $pending!==[];
    };
    putenv('UNIT_OCTANE_SOCKETS=1');
    putenv('UNIT_OCTANE_NAMED=1');
    putenv("UNIT_OCTANE_WORKERS=$slots");
    $ready = readyBatches($order,$runs,$queue);
    $next = static function () use ($ready,$queue,$runs,$root,$config,$priorities,$shared): array|false|null {
        while (true) {
            // Advance only now: the generator looks for new binaries when it resumes.
            static $started = false;
            if ($started) $ready->next();
            $started = true;
            if (!$ready->valid()) return false;
            $index = $ready->current();
            if ($index===null) return null;
            // mkdir is an atomic claim shared by all pools. A batch without its
            // completion record fails the run, even if a pool exits early.
            if (@mkdir("$queue/$index",0700)) break;
            if (!is_dir("$queue/$index")) throw new \RuntimeException('Cannot claim batch');
        }
        $binary = $runs[$index];
        $batch = dirname(realpath($binary));
        if (!is_executable($binary) || !is_file($batch.'/bindings.php') || !is_file($batch.'/adapter.php')) {
            throw new \RuntimeException('Expected a complete generated batch');
        }
        $report = json_decode(file_get_contents($batch.'/report.json'),true,flags:JSON_THROW_ON_ERROR);
        // Cases share the pool's boot only in the configured directories. With split_isolated, a case
        // that needs its own process no longer takes the other cases of its batch with it.
        $alone = array_fill_keys($report['isolated'] ?? [],true);
        $reuse = (!$alone || ($config['split_isolated'] ?? false)) && array_all($report['files'],static fn($file)=>
            !Suite::freshFile(substr($file['path'],strlen($root)+1)) &&
            array_any($config['shared'],static fn($prefix)=>str_starts_with($file['path'],$root.'/'.$prefix)));
        if ($reuse && $config['cached_boot']) {
            Suite::compileBoot($shared->application());
            gc_collect_cycles();
            gc_mem_caches();
        }
        return ['index'=>$index,'binary'=>$binary,'bindings'=>$batch.'/bindings.php','reuse'=>$reuse,'alone'=>$reuse ? $alone : [],'record'=>"$queue/$index.time",
            'limits'=>json_encode(caseLimits($report),JSON_THROW_ON_ERROR),'millis'=>$priorities[$index] ?? null,'classes'=>$config['classes'] ?? null];
    };
    if (!runPoolBatches($dir,$slots,$next,__DIR__.'/worker.php',$offset,$poll,(float)($config['timeout'] ?? 0))) $exit = 1;
} finally {
    $shared->terminate();
    foreach (glob("$dir/*") as $path) unlink($path);
    rmdir($dir);
}
exit($exit);
