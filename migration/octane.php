<?php
declare(strict_types=1);

namespace PestRustUnit;

use Laravel\Octane\Worker;
use RuntimeException;
use Throwable;

require_once __DIR__.'/unit/octane-task.php';

function slot(string $prefix, array $files, string $bootstrap, $ready, bool $reuse): never
{
    try {
        $setup = (static fn()=>require $bootstrap)();
        [$worker,$context] = $setup;
        $spawn = $setup[2] ?? null;
        $canBatch = $setup[3] ?? null;
        if ($canBatch !== null && !$canBatch instanceof \Closure) throw new RuntimeException('Invalid batch selector');
        if ($spawn !== null && (!$spawn instanceof \Closure || $reuse)) {
            throw new RuntimeException('Fresh process selection requires isolated slots');
        }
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
                // The child writes only once, after its last case. A long suite
                // can exceed default_socket_timeout without losing its worker.
                $read = [$monitor];
                $write = $except = null;
                if (stream_select($read,$write,$except,null)===false) {
                    throw new RuntimeException('Cannot monitor reusable worker');
                }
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
            if (!preg_match('/^(?:keep|case) ([0-9]+)(?: (case_[a-z0-9_]+))?\n$/D',(string)$command,$match) || !isset($files[$match[1]])) {
                fclose($in);
                fclose($out);
                $keep = false;
                continue;
            }
            $case = $match[2] ?? '';
            $bindings = $files[$match[1]];
            if ($canBatch && !$reuse && str_starts_with($command,'keep ') && $canBatch(dirname($bindings))) {
                // Hold a shared lease until EOF. The controller waits for all
                // leases before starting another binary with different bindings.
                $gate = fopen(dirname($prefix).'/batch.lock','rb');
                if (!$gate || !flock($gate,LOCK_SH)) throw new RuntimeException('Cannot lock batch');
                $pid = pcntl_fork();
                if ($pid < 0) throw new RuntimeException('Cannot fork batch');
                if (!$pid) {
                    serveBatch($worker,[$in,$out],$bindings,$context,$match[1],$case);
                }
                fclose($in);
                do {
                    $done = pcntl_waitpid($pid,$status);
                } while ($done === -1 && pcntl_get_last_error() === PCNTL_EINTR);
                // After a failure Rust opens the FIFOs again at this EOF. The child must not hold them.
                fclose($out);
                if ($done!==$pid || !pcntl_wifexited($status) || pcntl_wexitstatus($status)!==0) {
                    // A shutdown handler can fail after Rust has received its final ready frame.
                    if (!touch(dirname($prefix).'/batch.failed')) throw new RuntimeException('Cannot record failed worker');
                }
                fclose($gate);
                continue;
            }
            if (!$keep && str_starts_with($command,'keep ')) {
                fwrite($out,$reuse ? "reuse\n" : "isolated\n");
            }
            if ($reuse) {
                serveReusableCase($worker,[$in,$out],$bindings,$context,$case);
                $keep = str_starts_with($command,'keep ');
                if ($keep) {
                    fwrite($out,"done\nready\n");
                } else {
                    acknowledge([$in,$out]);
                    fclose($in);
                    fwrite($out,"ok\n");
                    fclose($out);
                }
                continue;
            }
            // Some system libraries (notably macOS DNS) require exec after fork.
            // Preserve the same Octane bootstrap, streams and shutdown handshake.
            if ($spawn && $spawn($case,dirname($bindings))) {
                $child = proc_open([PHP_BINARY,__FILE__,'--task',$bootstrap,$bindings,$case],
                    [1=>['redirect',2],3=>$in,4=>$out],$unused);
                fclose($in);
                if ($child && proc_close($child)===0) @fwrite($out,"ok\n");
                fclose($out);
                continue;
            }
            $pid = pcntl_fork();
            if ($pid === 0) serveCase($worker,[$in,$out],$bindings,$context,false,$case);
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
        fwrite(STDERR,$type.(getenv('UNIT_SUITE_DETAILS')==='1' ? ': '.$e->getMessage() : ' (set UNIT_SUITE_DETAILS=1 to see the message)').PHP_EOL);
        exit(1);
    }
}

if ($argc===5 && $argv[1]==='--task' && PHP_SAPI==='cli') {
    [$worker,$context] = (static fn($path)=>require $path)($argv[2]);
    serveCase($worker,[fopen('php://fd/3','rb'),fopen('php://fd/4','wb')],$argv[3],$context,false,$argv[4]);
}

if ($argc < 4 || !is_file($argv[1]) || !ctype_digit($argv[2]) || $argv[2]<1 || $argv[2]>64 ||
    PHP_SAPI !== 'cli' || !function_exists('pcntl_fork') || !function_exists('posix_mkfifo')) {
    throw new RuntimeException('Usage: php migration/octane.php BOOTSTRAP WORKERS [--manual] [--reuse|--batch-reuse] RUN [RUN ...] (CLI with pcntl and posix)');
}
putenv('APP_ENV=testing');
$runs = array_slice($argv,3);
$batch = $runs[0] === '--batch-reuse';
if ($batch) {
    array_shift($runs);
    if (in_array($runs[0] ?? null,['--manual','--reuse'],true)) throw new RuntimeException('Expected generated batch binaries');
}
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
    if (($reuse || $batch) && (!is_file($dir.'/adapter.php') ||
        !str_contains(file_get_contents($dir.'/adapter.php'),'function runSession('))) {
        throw new RuntimeException('Regenerate the suite for channel reuse');
    }
    $files[] = $dir.'/bindings.php';
    if (!is_file($dir.'/bindings.php') ||
        !is_file($dir.'/report.json') || !is_file($dir.'/adapter.php') ||
        !str_contains(file_get_contents($dir.'/adapter.php'),'$octaneStream')) {
        throw new RuntimeException("Regenerate the service suite in $dir with unit.php");
    }
}
$pipesRoot = sys_get_temp_dir();
$pool=getenv('UNIT_POOL')==='1';
if (getenv('UNIT_FORK_TEMP') || $pool) {
    // The task replaces its own temporary directory. Keep the supervisor's pipes outside it.
    if ((!$pool && getenv('UNIT_FORK_TEMP')!=='1') || getenv('UNIT_PROJECT')!=='isolated' ||
        !$pipesRoot || !getenv('UNIT_STORAGE') || $reuse || $batch!==$pool || $manual || $argv[2]!=='1' || realpath($pipesRoot)!==$pipesRoot ||
        $pipesRoot!==realpath(getenv('UNIT_STORAGE')).'/case') throw new RuntimeException('Invalid isolated directory');
    $pipesRoot=dirname($pipesRoot);
}
$dir = $pipesRoot.'/unit-'.bin2hex(random_bytes(8));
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
            putenv('UNIT_OCTANE_SLOT='.($i+1));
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
    putenv('UNIT_OCTANE_SOCKETS');
    putenv('UNIT_OCTANE_NAMED=1');
    putenv($manual ? 'UNIT_OCTANE_MANUAL=1' : 'UNIT_OCTANE_MANUAL');
    $gate = $batch ? fopen("$dir/batch.lock",'w+b') : null;
    putenv($reuse || $batch ? 'UNIT_OCTANE_CHANNELS=1' : 'UNIT_OCTANE_CHANNELS');
    putenv("UNIT_OCTANE_DIR=$dir");
    putenv("UNIT_OCTANE_WORKERS=$argv[2]");
    foreach ($runs as $index=>$run) {
        if ($pool) {
            // All supervisors have the same ordered list. Atomic mkdir claims
            // each job once. The runner verifies every case after shutdown.
            $claim=dirname($pipesRoot).'/queue/'.$index;
            if (!@mkdir($claim,0700)) {
                if (is_dir($claim)) continue;
                throw new RuntimeException('Cannot claim Unit job');
            }
            $started=hrtime(true);
            fwrite(STDERR,"UNIT_BEGIN $index\n");
        }
        putenv("UNIT_OCTANE_SUITE=$index");
        if (getenv('UNIT_REPORT_CASES')) fwrite(STDERR,"BATCH $index\n");
        // Inherit the descriptors. Passing PHP's STDIO streams through proc_open
        // can reset a shared seekable log offset and overwrite concurrent results.
        $process = proc_open([realpath($run),'--test-threads='.$argv[2]],[],$pipes);
        if (!$process) throw new RuntimeException('Cannot start test binary');
        if (proc_close($process) !== 0) $exit = 1;
        if ($batch) {
            if (!flock($gate,LOCK_EX)) throw new RuntimeException('Cannot drain batch');
            if (is_file("$dir/batch.failed")) $exit = 1;
            flock($gate,LOCK_UN);
            if ($pool) fprintf(STDERR,"UNIT_END %d %d\n",$index,hrtime(true)-$started);
        }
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
