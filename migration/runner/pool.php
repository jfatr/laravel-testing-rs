<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;

// One pool: php pool.php SLOTS OFFSET QUEUE BINARY...
// It boots the application once and forks a child per case slot.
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
foreach (array_keys($shared->application()['db']->getConnections()) as $name) $shared->application()['db']->purge($name);
$dir = sys_get_temp_dir().'/unit-'.bin2hex(random_bytes(8));
if (!mkdir($dir,0700)) throw new \RuntimeException('Cannot create private pipe directory');
$exit = 0;
try {
    for ($i=0;$i<$slots;++$i) {
        if (!touch("$dir/$i.lock")) throw new \RuntimeException('Cannot create slot lock');
    }
    putenv('UNIT_OCTANE_SOCKETS=1');
    putenv('UNIT_OCTANE_NAMED=1');
    putenv("UNIT_OCTANE_DIR=$dir");
        putenv("UNIT_OCTANE_WORKERS=$slots");
    foreach (readyBatches($order,$runs,$queue) as $index) {
        // mkdir is an atomic claim shared by all pools. A batch without its
        // completion record fails the run, even if a pool exits early.
        if (!@mkdir("$queue/$index",0700)) {
            if (is_dir("$queue/$index")) continue;
            throw new \RuntimeException('Cannot claim batch');
        }
        putenv(isset($priorities[$index]) ? 'UNIT_CASE_MILLIS='.$priorities[$index] : 'UNIT_CASE_MILLIS');
        $binary = $runs[$index];
        $start = hrtime(true);
        $batch = dirname(realpath($binary));
        if (!is_executable($binary) || !is_file($batch.'/bindings.php') || !is_file($batch.'/adapter.php')) {
            throw new \RuntimeException('Expected a complete generated batch');
        }
        $report = json_decode(file_get_contents($batch.'/report.json'),true,flags:JSON_THROW_ON_ERROR);
        // Cases share the pool's boot only in the configured directories.
        $reuse = empty($report['isolated']) && array_all($report['files'],static fn($file)=>
            array_any($config['shared'],static fn($prefix)=>str_starts_with($file['path'],$root.'/'.$prefix)));
        putenv('UNIT_CASE_LIMITS='.json_encode(caseLimits($report),JSON_THROW_ON_ERROR));
        if ($reuse && $config['cached_boot']) {
            Suite::compileBoot($shared->application());
            gc_collect_cycles();
            gc_mem_caches();
        }
        if (!runPoolBatch($dir,$slots,$binary,$index,$batch.'/bindings.php',__DIR__.'/worker.php',$reuse,$offset)) $exit = 1;
        file_put_contents("$queue/$index.time",(string)((hrtime(true)-$start)/1e9));
    }
} finally {
    $shared->terminate();
    foreach (glob("$dir/*") as $path) unlink($path);
    rmdir($dir);
}
exit($exit);
