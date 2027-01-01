<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Contracts\Console\Kernel;
use Illuminate\Pagination\PaginationState;
use Laravel\Octane\CurrentApplication;
use Laravel\Octane\Events\TaskReceived;
use Laravel\Octane\Octane;

// The bootstrap of each case slot, forked from a pool, or of a case that
// needs a new PHP process. It returns [worker, context factory, spawn rule].
require_once __DIR__.'/functions.php';
require_once __DIR__.'/suite.php';
require_once __DIR__.'/permits.php';
require_once __DIR__.'/clock.php';
require_once __DIR__.'/order.php';
require_once __DIR__.'/memory.php';
if (getenv('LARAVEL_TESTING_RS_DATA')) require_once __DIR__.'/rust-data.php';
$slot = getenv('UNIT_OCTANE_SLOT');
if (!$slot || !ctype_digit($slot) || getenv('APP_ENV')!=='testing') throw new \RuntimeException('Expected a numbered worker slot');
Suite::useWorkerDatabases($slot);
if (Suite::$worker) {
    $worker = Suite::$worker;
} else {
    [$worker] = require dirname(__DIR__).'/unit/octane-bootstrap.php';
    $worker->application()->make(Kernel::class)->bootstrap();
    Suite::initialize($worker->application(),[]);
}
Suite::pointConnections($worker->application(),$slot);
Suite::useConnector($worker->application());
Suite::hook('application')?->__invoke($worker->application());
// Cases of a shared batch boot from this slot's configuration, with its own databases.
if (Suite::$sharedBatch && Suite::config()['cached_boot']) {
    \Illuminate\Foundation\Testing\CachedState::$cachedConfig = $worker->application()['config']->all();
}
if (!Suite::$worker && getenv('UNIT_CASE_TEMP')) {
    $private = getenv('UNIT_CASE_TEMP');
    if ($private!==sys_get_temp_dir() || realpath($private)!==$private || is_link($private) ||
        !preg_match('/^unit-[a-f0-9]{24}$/D',basename($private))) {
        throw new \LogicException('Expected private case directory');
    }
    define('UNIT_PRIVATE_TEMP',$private);
}

$shared = Suite::$sharedBatch;
// --tia-record: the laravel_tia extension records the PHP functions each case runs, from its context's
// open to its close, and the files it reads. One line per case, in this process's file of the run's
// directory. What was read before the case, or while its application booted, is apart: "boot".
$tia = getenv('UNIT_TIA_DIR') ?: null;
if ($tia!==null && !function_exists('laravel_tia_reset')) $tia = null;
$record = static function (string $path) use ($tia): void {
    [$reads,$boot] = Suite::takeReads();
    $line = json_encode(['test'=>$path,'functions'=>laravel_tia_take(),'reads'=>$reads,'boot'=>$boot],JSON_UNESCAPED_SLASHES|JSON_THROW_ON_ERROR);
    file_put_contents($tia.'/'.getmypid().'.jsonl',$line."\n",FILE_APPEND|LOCK_EX);
};
orphaned();
$context = static function ($sandbox, string $case, string $directory) use ($worker,$shared,$tia,$record): object {
    // Without its pool the run has failed, and the next one uses these databases.
    if (orphaned()) throw new \RuntimeException('The pool of this process has ended');
    caseClock($case);
    beginCase($case,$directory);
    if (getenv('UNIT_STATE')) {
        require_once __DIR__.'/state.php';
        State::visit($case,$directory,$worker->application());
    }
    if (!$shared) {
        // Laravel flushes the fixture's application in tearDown. Octane still needs both
        // the worker (e.g. CollectGarbage reads its config) and its task sandbox to
        // dispatch TaskTerminated. Prepare a separate copy for this isolated case.
        $app = clone $worker->application();
        CurrentApplication::set($app);
        // The console of the original runs its commands with the original's services: a double of the case wouldn't be seen.
        $kernel = $app->make(Kernel::class);
        if ($kernel instanceof \Illuminate\Foundation\Console\Kernel) {
            $kernel = clone $kernel;
            (new \ReflectionProperty(\Illuminate\Foundation\Console\Kernel::class,'app'))->setValue($kernel,$app);
            $kernel->setArtisan(null);
            $app->instance(Kernel::class,$kernel);
        }
        $event = new TaskReceived($app,$app,static fn()=>null);
        foreach (Octane::prepareApplicationForNextOperation() as $listener) $app->make($listener)->handle($event);
        // Octane clones the URL generator and gives it its request again only for a request, not for a
        // task. Without the request the clone keeps the route generator of the original, which reads
        // the original's root: route() would not see a root the case forces.
        $url = $app['url'];
        if ($url instanceof \Illuminate\Routing\UrlGenerator) $url->setRequest($url->getRequest());
        PaginationState::resolveUsing($app);
        Suite::ownServices($worker->application(),$app);
    }
    // Collect unreachable applications before the next case builds routes and fixtures.
    if ($shared) collectBetweenCases(Suite::config()['reuse_postgres'] ? 8 : 4);
    pauseCollector();
    $path = Suite::source($case,$directory);
    if ($tia!==null) {
        Suite::noteReads(true);
        // PHP keeps the last file it asked the system about: the case would not ask again.
        clearstatcache();
        laravel_tia_reset();
    }
    static $limits = null;
    $limits ??= json_decode(getenv('UNIT_CASE_LIMITS') ?: '[]',true,flags:JSON_THROW_ON_ERROR);
    $permit = null;
    if (isset($limits[$case])) {
        // The time that other cases of its group take is not this one's.
        caseClock(null);
        $permit = permit(getenv('UNIT_SUITE_QUEUE'),...$limits[$case]);
        caseClock($case);
    }
    try {
        Suite::loadSupport($case,$directory);
        if ($permit && $limits[$case][0]===WRITE_GROUP) Suite::keepsPermit();
        elseif ($permit && Suite::$writes) Suite::writing(); // A configured group still needs the file lock.
        $class = Suite::whole($case,$directory) ? null : Suite::contextFor($path);
        if ($class===null) return new OctaneCase(new \stdClass,static function () use ($permit,$tia,$record,$path): void {
            if ($permit) release($permit);
            Suite::endWriting();
            if ($tia!==null) $record($path);
        });
        $test = Suite::testCase($class,$case,$directory);
        $test->laravelTestingRsOpen($path,$shared ? null : $app);
    } catch (\Throwable $error) {
        if ($permit) release($permit);
        Suite::endWriting();
        throw $error;
    }
    return new OctaneCase($test,static function () use ($test,$permit,$tia,$record,$path): void {
        try {
            $test->laravelTestingRsClose();
        } finally {
            if ($permit) release($permit);
            Suite::endWriting();
            if ($tia!==null) $record($path);
        }
    });
};

// Cases the report marks isolated, and the suite's [[fresh]] files, run in a new PHP process.
$spawn = static function (string $case, string $directory): bool {
    $report = json_decode(file_get_contents($directory.'/report.json'),true,flags:JSON_THROW_ON_ERROR);
    if (in_array($case,$report['isolated'] ?? [],true)) return true;
    return Suite::fresh($case,$directory);
};
return [$worker,$context,$spawn];
