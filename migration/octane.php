<?php
declare(strict_types=1);

namespace PestRustUnit;

use Laravel\Octane\Worker;
use Laravel\Octane\Swoole\TaskResult;
use RuntimeException;
use Throwable;

// One boot per slot. Only fork a single-threaded CLI process with no live
// external connections. By default the child lives for exactly one case.
// --reuse is for audited cases that can safely share application statics.
function serveCase(Worker $worker, $stream, string $bindings, ?\Closure $context, bool $reuse): void
{
    $result = $worker->handleTask(static function () use ($stream,$bindings,$context,$reuse) {
        if ($reuse && app()->bound('config')) app()->instance('config',clone app('config'));
        $octaneStream = $stream;
        $octaneContext = $context ? $context(app()) : null;
        if ($reuse) {
            $reuseSession = true;
            require_once $bindings;
            runSession($stream,$octaneContext,true);
        } else {
            require $bindings;
        }
        return true;
    });
    if (!$result instanceof TaskResult || $result->result !== true) {
        if ($result instanceof \Laravel\Octane\Exceptions\TaskExceptionResult) throw $result->getOriginal();
        throw new RuntimeException('Unexpected Octane task result');
    }
    if (!$reuse) {
        fwrite($stream[1],"done\n");
        exit(0);
    }
}

function slot(string $prefix, array $files, string $bootstrap, $ready, bool $reuse): never
{
    try {
        [$worker,$context] = (static fn()=>require $bootstrap)();
        if (!$worker instanceof Worker || ($context !== null && !$context instanceof \Closure)) {
            throw new RuntimeException('Expected a booted Octane worker and optional context factory');
        }
        $worker->application();
        fwrite($ready,"ready\n");
        fclose($ready);
        // A pristine supervisor owns the booted application. A failed
        // reusable child drops its pipes; the supervisor resumes isolated
        // execution for this slot, even after a fatal PHP error or exit().
        if ($reuse) {
            [$monitor,$signal] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
            $pid = pcntl_fork();
            if ($pid < 0) throw new RuntimeException('Cannot start reusable slot');
            if ($pid) {
                fclose($signal);
                $stopped = fgets($monitor) === "stop\n";
                fclose($monitor);
                pcntl_waitpid($pid,$status);
                if ($stopped) {
                    $worker->terminate();
                    exit(pcntl_wifexited($status) ? pcntl_wexitstatus($status) : 1);
                }
                $reuse = false;
            } else {
                fclose($monitor);
            }
        }
        $keep = false;
        while (true) {
            if (!$keep) $in = fopen("$prefix.in",'rb');
            $command = fgets($in,64);
            if ($command === "stop\n" || ($keep && $command === false)) break;
            if ($command === false) {
                fclose($in);
                continue;
            }
            if (!$keep) $out = fopen("$prefix.out",'wb');
            if (!preg_match('/^(?:keep|case) ([0-9]+)\n$/D',(string)$command,$match) || !isset($files[$match[1]])) {
                fclose($in);
                fclose($out);
                $keep = false;
                continue;
            }
            if (!$keep && str_starts_with($command,'keep ')) {
                fwrite($out,$reuse ? "reuse\n" : "isolated\n");
            }
            if ($reuse) {
                $timezone = date_default_timezone_get();
                serveCase($worker,[$in,$out],$files[$match[1]],$context,true);
                date_default_timezone_set($timezone);
                if (class_exists(\Carbon\Carbon::class,false)) \Carbon\Carbon::setTestNow();
                $keep = str_starts_with($command,'keep ');
                if ($keep) {
                    fwrite($out,"done\nready\n");
                } else {
                    fclose($in);
                    fwrite($out,"done\nok\n");
                    fclose($out);
                }
                continue;
            }
            $pid = pcntl_fork();
            if ($pid === 0) serveCase($worker,[$in,$out],$files[$match[1]],$context,false);
            if ($pid < 0) throw new RuntimeException('Cannot fork task');
            fclose($in);
            do {
                $done = pcntl_waitpid($pid,$status);
            } while ($done === -1 && pcntl_get_last_error() === PCNTL_EINTR);
            if ($done === $pid && pcntl_wifexited($status) && pcntl_wexitstatus($status) === 0) {
                @fwrite($out,"ok\n");
            }
            fclose($out);
        }
        if ($reuse) fwrite($signal,"stop\n");
        else $worker->terminate();
        exit(0);
    } catch (Throwable $e) {
        $type = $e instanceof \Laravel\Octane\Exceptions\TaskException ? $e->getClass() : $e::class;
        fwrite(STDERR,$type.': '.$e->getMessage().PHP_EOL);
        exit(1);
    }
}

if ($argc < 4 || !is_file($argv[1]) || !ctype_digit($argv[2]) || $argv[2]<1 || $argv[2]>64 ||
    PHP_SAPI !== 'cli' || !function_exists('pcntl_fork') || !function_exists('posix_mkfifo')) {
    throw new RuntimeException('Usage: php migration/octane.php BOOTSTRAP WORKERS [--manual] [--reuse] RUN [RUN ...] (CLI with pcntl and posix)');
}
putenv('APP_ENV=testing');
$runs = array_slice($argv,3);
$manual = $runs[0] === '--manual';
if ($manual) array_shift($runs);
if (!$runs) throw new InvalidArgumentException('Expected a Unit binary');
$reuse = $runs[0] === '--reuse';
if ($reuse) {
    array_shift($runs);
    if (count($runs)!==1) throw new RuntimeException('Use one unit-batch binary with --reuse');
}
$files = [];
foreach ($runs as $run) {
    if (!is_file($run) || !is_executable($run)) throw new RuntimeException("Invalid binary: $run");
    if ($manual) {
        $files[] = __DIR__.'/unit/manual.php';
        continue;
    }
    $dir = dirname(realpath($run));
    if ($reuse && (!is_file($dir.'/adapter.php') ||
        !str_contains(file_get_contents($dir.'/adapter.php'),'function runSession('))) {
        throw new RuntimeException('Regenerate the suite for --reuse');
    }
    $files[] = $dir.'/bindings.php';
    if (!is_file($dir.'/bindings.php') || !is_file($dir.'/strict.php') ||
        !is_file($dir.'/report.json') || !is_file($dir.'/adapter.php') ||
        !str_contains(file_get_contents($dir.'/adapter.php'),'$octaneStream')) {
        throw new RuntimeException("Regenerate the service suite in $dir with unit.php");
    }
}
$dir = sys_get_temp_dir().'/unit-'.bin2hex(random_bytes(8));
if (!mkdir($dir,0700)) throw new RuntimeException('Cannot create private pipe directory');
$children = $pending = [];
$exit = 0;
try {
    for ($i=0;$i<(int)$argv[2];++$i) {
        $prefix = "$dir/$i";
        if (!touch("$prefix.lock") || !posix_mkfifo("$prefix.in",0600) || !posix_mkfifo("$prefix.out",0600)) {
            throw new RuntimeException('Cannot create worker pipes');
        }
        [$parent,$child] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
        $pid = pcntl_fork();
        if ($pid < 0) throw new RuntimeException('Cannot fork worker');
        if (!$pid) {
            fclose($parent);
            slot($prefix,$files,realpath($argv[1]),$child,$reuse);
        }
        fclose($child);
        $pending[$i] = [$pid,$parent];
    }
    $failed = false;
    foreach ($pending as $i=>[$pid,$parent]) {
        if (fgets($parent) === "ready\n") $children[$i] = $pid;
        else {
            pcntl_waitpid($pid,$status);
            $failed = true;
        }
        fclose($parent);
        unset($pending[$i]);
    }
    if ($failed) throw new RuntimeException('Octane boot failed');
    putenv('UNIT_BOOTSTRAP');
    putenv($manual ? 'UNIT_OCTANE_MANUAL=1' : 'UNIT_OCTANE_MANUAL');
    putenv($reuse ? 'UNIT_OCTANE_CHANNELS=1' : 'UNIT_OCTANE_CHANNELS');
    putenv("UNIT_OCTANE_DIR=$dir");
    putenv("UNIT_OCTANE_WORKERS=$argv[2]");
    foreach ($runs as $index=>$run) {
        putenv("UNIT_OCTANE_SUITE=$index");
        $process = proc_open([realpath($run),'--test-threads='.$argv[2]],[STDIN,['pipe','w'],STDERR],$pipes);
        if (!$process) throw new RuntimeException('Cannot start test binary');
        stream_copy_to_stream($pipes[1],STDOUT);
        fclose($pipes[1]);
        if (proc_close($process) !== 0) $exit = 1;
    }
} finally {
    // A partial pool startup can leave workers waiting for their first case.
    foreach ($pending as $i=>[$pid,$parent]) {
        if (fgets($parent) === "ready\n") $children[$i] = $pid;
        else pcntl_waitpid($pid,$status);
        fclose($parent);
    }
    // Keep stop frames queued while a failed reusable child is being reaped.
    $stops = [];
    foreach ($children as $i=>$pid) {
        // Open both ends so a worker that already died cannot block cleanup.
        $stop = fopen("$dir/$i.in",'r+b');
        fwrite($stop,"stop\n");
        $stops[] = $stop;
    }
    foreach ($children as $pid) {
        if (pcntl_waitpid($pid,$status) !== $pid || !pcntl_wifexited($status) || pcntl_wexitstatus($status)) $exit = 1;
    }
    foreach ($stops as $stop) fclose($stop);
    foreach (glob("$dir/*") as $path) unlink($path);
    rmdir($dir);
}
exit($exit);
