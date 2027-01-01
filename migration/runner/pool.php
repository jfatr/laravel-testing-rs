<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;

// One pool: php pool.php SLOTS OFFSET QUEUE BINARY...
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
if (PHP_SAPI!=='cli' || $argc<5 || !ctype_digit($argv[1]) || !ctype_digit($argv[2]) || $argv[1]<1 || $argv[1]>64 ||
    getenv('APP_ENV')!=='testing' || getenv('DB_DATABASE')!==$config['database']) {
    throw new \RuntimeException('Expected pool.php SLOTS OFFSET QUEUE BINARY... from run.php');
}
[$shared] = require dirname(__DIR__).'/unit/octane-bootstrap.php';
$shared->application()->make(Kernel::class)->bootstrap();
// A forked child must never share a live database connection.
foreach (array_keys($shared->application()['db']->getConnections()) as $name) $shared->application()['db']->purge($name);
Suite::$worker = $shared;
$slots = (int)$argv[1];
$offset = (int)$argv[2];
$queue = $argv[3];
$runs = array_slice($argv,4);
$order = json_decode(file_get_contents("$queue/order"),true,flags:JSON_THROW_ON_ERROR);
$priorities = json_decode(file_get_contents("$queue/priorities"),true,flags:JSON_THROW_ON_ERROR);
$files = json_decode(file_get_contents("$queue/files"),true,flags:JSON_THROW_ON_ERROR);
$check = $order;
sort($check);
if ($check!==array_keys($runs)) throw new \RuntimeException('Invalid batch schedule');
Suite::initialize($shared->application(),$files);
Suite::rememberMissingServiceNames();
// OPcache's memory already gives them to every slot. And the map of a case would not have what it finds loaded.
$classes = is_dir($config['compiled'] ?? '') ? $config['compiled'].'/classes.json' : null;
if ((!ini_get('opcache.enable_cli') || ini_get('opcache.file_cache_only')) && !getenv('UNIT_TIA_DIR')) KeptClasses::start($root,$classes,$files);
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
    $warm = WarmStart::pays($priorities);
    $poll = static function () use (&$pending,$queue,&$warm,$shared,$files,$dir,$offset): bool {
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
            if ($warm) {
                $warm = false;
                $why = WarmStart::run($shared->application(),$token,$files);
                if ($why!==null) {
                    // What it left stays in this process: begin again without it.
                    if ($offset===0) fwrite(STDERR,"NOTE each process of this run sets up its own statics: $why\n");
                    foreach (glob("$dir/*") as $path) unlink($path);
                    rmdir($dir);
                    [$command,$environment] = unserialize(file_get_contents("$queue/pool-$offset"),['allowed_classes'=>false]);
                    pcntl_exec($command[0],array_slice($command,1),['UNIT_WARM'=>'0']+$environment);
                    throw new \RuntimeException('Cannot start the pool again');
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
    // Before it claims a batch: the pool may have to begin again.
    while ($warm) {
        $poll();
        usleep(5_000);
    }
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
        KeptClasses::take($queue);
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
        // A body with no PHP calls still needs Pest's fixture when its file has a base class.
        $mapped = '';
        if ($config['contexts'] ?? null) {
            // Empty files, including abstract PHPUnit contracts, have no context.
            // Keep the bitmap aligned with the file indices of the active cases.
            $active = array_fill_keys(array_column($report['cases'],'file'),true);
            foreach ($report['files'] as $indexOfFile=>$file) {
                if (!isset($active[$indexOfFile])) {
                    $mapped .= '0';
                    continue;
                }
                $path = substr($file['path'],strlen($root)+1);
                $class = Suite::contextFor($path);
                $mapped .= $class && $class::laravelTestingRsNeedsFixture($path) ? '1' : '0';
            }
        }
        return ['mapped'=>$mapped,'index'=>$index,'binary'=>$binary,'bindings'=>$batch.'/bindings.php','reuse'=>$reuse,'alone'=>$reuse ? $alone : [],'record'=>"$queue/$index.time",
            'limits'=>json_encode(caseLimits($report),JSON_THROW_ON_ERROR),'millis'=>$priorities[$index] ?? null,
            'order'=>is_file("$queue/cases-$index") ? "$queue/cases-$index" : null];
    };
    if (!runPoolBatches($dir,$slots,$next,__DIR__.'/worker.php',$offset,$poll,(float)($config['timeout'] ?? 0))) $exit = 1;
    KeptClasses::take($queue);
    KeptClasses::keep($classes);
} finally {
    $shared->terminate();
    foreach (glob("$dir/*") as $path) unlink($path);
    rmdir($dir);
}
exit($exit);
