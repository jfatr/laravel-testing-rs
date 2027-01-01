<?php
declare(strict_types=1);

namespace PestRustUnit;

require_once __DIR__.'/crash.php';
require_once __DIR__.'/clock.php';
require_once __DIR__.'/classes-kept.php';

// One parent watches idle sockets. An active child owns the only reader for
// its slot. A notification socket reaches EOF on both normal and fatal exits, unless
// the case left a program running: it inherits that socket. So ask for the child as well.
//
// A slot never waits for the longest case of a batch. When a binary has no more
// cases to begin it says so on its descriptor 3 and gives its slots back, and the
// next binary starts on them. $next returns the next batch, null while the
// builder still compiles it, or false at the end. $poll, while it returns true,
// runs every few milliseconds: some slots still wait for their database. A case that
// runs for more than $timeout seconds loses its process; 0 is no limit.
function runPoolBatches(string $dir, int $slots, \Closure $next, string $bootstrap, int $offset=0, ?\Closure $poll=null, float $timeout=0): bool
{
    $batches = $children = [];
    $success = $more = true;
    try {
        while (true) {
            if (abandoned()) throw new \RuntimeException('The command of this run has ended');
            $waiting = $poll && $poll();
            if (!$waiting) $poll = null;
            if ($more && count($children)<$slots && array_all($batches,static fn($batch)=>$batch['drained'])) {
                $batch = $next();
                if ($batch) $batches[$batch['index']] = startBatch($dir,$slots,$batch);
                elseif ($batch===false) $more = false;
                else $waiting = true;
            }
            if (!$batches && !$children) {
                if (!$more) break;
                usleep(10000);
                continue;
            }
            $read = [];
            // One that closed its end runs its last functions: soon there is a result to ask for.
            // The longer it takes, the longer the pause: a tenth of the time since then, in microseconds.
            $ending = 100_000;
            foreach ($children as $i=>$child) {
                if (!$child['ended']) $read["child $i"] = $child['notify'];
                else $ending = min($ending,max(200,intdiv(hrtime(true)-$child['ended'],10_000)));
            }
            foreach ($batches as $index=>$batch) {
                $read["batch $index"] = $batch['signal'];
                foreach ($batch['listeners'] as $i=>$listener) if (!isset($children[$i])) $read["slot $i $index"] = $listener;
            }
            $write = $except = null;
            $pause = $waiting ? ($poll ? 2000 : 10000) : 100_000;
            if ($ending<100_000) $pause = min($pause,$ending);
            // Every slot that is left can be at its end.
            if (!$read) usleep($pause);
            elseif (stream_select($read,$write,$except,0,$pause)===false) {
                throw new \RuntimeException('Cannot monitor workers');
            }
            foreach (array_keys($children) as $i) {
                if (isset($read["child $i"])) $children[$i]['ended'] = hrtime(true);
                unset($read["child $i"]);
                $ok = waitForSlot($children[$i]['pid'],false,"$dir/clock-$i",$children[$i]['log']);
                if ($ok===null) {
                    if ($timeout<=0) continue;
                    // Its FAIL line, from the test binary, comes after this one. That binary can have died before.
                    if ($case = endLateCase("$dir/clock-$i",$timeout)) {
                        fwrite(is_resource($children[$i]['log']) ? $children[$i]['log'] : STDERR,"TIMEOUT $case $timeout\n");
                    } elseif ($children[$i]['ended'] && hrtime(true)-$children[$i]['ended']>$timeout*1e9) {
                        @unlink("$dir/clock-$i");
                        endProcess($children[$i]['pid']);
                    }
                    continue;
                }
                if (!$ok) {
                    $success = false;
                    // The results of the cases do not tell this: the summary names the batch.
                    if ($children[$i]['record']) touch($children[$i]['record'].'.broken');
                }
                fclose($children[$i]['notify']);
                closeSlot($children[$i],$ok);
                unset($children[$i]);
            }
            foreach ($read as $key=>$stream) {
                [$kind,$i] = $words = explode(' ',$key);
                if ($kind==='batch') {
                    if ((string)fread($stream,64)!=='') {
                        $batches[$i]['drained'] = true;
                        continue;
                    }
                    if (!finishBatch($batches[$i])) $success = false;
                    unset($batches[$i]);
                } elseif (!isset($children[$i]) && isset($batches[$words[2]])) {
                    $batch = $batches[$words[2]];
                    $in = $out = stream_socket_accept($stream,0);
                    if (!$in) throw new \RuntimeException('Cannot accept worker connection');
                    [$watch,$notify] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
                    // What a process that died left there is not of this one.
                    @unlink("$dir/clock-$i");
                    $pid = pcntl_fork();
                    if ($pid<0) throw new \RuntimeException('Cannot fork test worker');
                    if (!$pid) {
                        fclose($watch);
                        putenv("UNIT_CASE_CLOCK=$dir/clock-$i");
                        putenv($timeout>0 ? 'UNIT_CASE_TIMEOUT=1' : 'UNIT_CASE_TIMEOUT');
                        foreach ($batches as $other) foreach ([$other['signal'],...$other['listeners']] as $fd) fclose($fd);
                        foreach ($children as $child) foreach ([$child['notify'],$child['output']] as $fd) fclose($fd);
                        serveSlot($in,$out,$batch,$bootstrap,$offset+(int)$i+1);
                    }
                    fclose($notify);
                    // Only the child knows which case it got. One that runs alone ends with this process's ok.
                    $children[$i] = ['pid'=>$pid,'record'=>$batch['record'] ?? null,'notify'=>$watch,'output'=>$out,'log'=>$batch['log'],'ended'=>0,
                        'shared'=>$batch['reuse'] && empty($batch['alone'])];
                }
            }
        }
    } finally {
        try {
            // All of them first: without the run's folder, finishing one can fail.
            foreach ($batches as $batch) proc_terminate($batch['process']);
            foreach ($batches as $batch) finishBatch($batch);
        } finally {
            foreach ($children as $child) {
                fclose($child['notify']);
                closeSlot($child,false);
                endProcess($child['pid']);
                if (!waitForSlot($child['pid'])) $success = false;
            }
        }
    }
    return $success;
}

function startBatch(string $dir, int $slots, array $batch): array
{
    // Each binary has its own sockets. The slot locks are the pool's.
    $own = $dir.'/'.$batch['index'];
    if (!mkdir($own,0700)) throw new \RuntimeException('Cannot create batch directory');
    $listeners = [];
    for ($i=0;$i<$slots;++$i) {
        if (!symlink("$dir/$i.lock","$own/$i.lock")) throw new \RuntimeException('Cannot share slot lock');
        $listeners[$i] = stream_socket_server("unix://$own/$i.sock",$error,$message);
        if (!$listeners[$i]) throw new \RuntimeException("Cannot listen on worker socket: $message");
    }
    putenv("UNIT_OCTANE_DIR=$own");
    putenv('UNIT_OCTANE_SUITE='.$batch['index']);
    putenv('UNIT_OCTANE_CHANNELS=1');
    putenv('UNIT_OCTANE_SHARED=1');
    putenv('UNIT_OCTANE_POOL='.getmypid());
    putenv(empty($batch['alone']) ? 'UNIT_OCTANE_MIXED' : 'UNIT_OCTANE_MIXED=1');
    putenv(isset($batch['millis']) ? 'UNIT_CASE_MILLIS='.$batch['millis'] : 'UNIT_CASE_MILLIS');
    putenv(isset($batch['order']) ? 'UNIT_CASE_ORDER='.$batch['order'] : 'UNIT_CASE_ORDER');
    // Two binaries can run at once. Keep the output of each together for the result reader.
    $log = tmpfile();
    if (!$log) throw new \RuntimeException('Cannot buffer batch output');
    $mapped = $batch['mapped'] ?? '';
    putenv($mapped==='' ? 'LARAVEL_TESTING_RS_FIXTURES' : 'LARAVEL_TESTING_RS_FIXTURES='.$mapped);
    $version = class_exists(\PHPUnit\Runner\Version::class) ? \PHPUnit\Runner\Version::id() : null;
    $legacy = $version && version_compare($version,str_starts_with($version,'12.') ? '12.5.43' : '13.4.6','<');
    putenv($legacy ? 'LARAVEL_TESTING_RS_LEGACY_CLEANUP=1' : 'LARAVEL_TESTING_RS_LEGACY_CLEANUP');
    $process = proc_open([realpath($batch['binary']),"--test-threads=$slots"],[1=>$log,2=>$log,3=>['pipe','w']],$pipes);
    if (!$process) throw new \RuntimeException('Cannot start test binary');
    return $batch+['process'=>$process,'signal'=>$pipes[3],'log'=>$log,'listeners'=>$listeners,'directory'=>$own,'drained'=>false,'start'=>hrtime(true)];
}

function finishBatch(array $batch): bool
{
    fclose($batch['signal']);
    $success = proc_close($batch['process'])===0;
    foreach ($batch['listeners'] as $listener) fclose($listener);
    foreach (glob($batch['directory'].'/*') as $path) unlink($path);
    rmdir($batch['directory']);
    rewind($batch['log']);
    $output = (string)stream_get_contents($batch['log']);
    if ($output!=='' && !str_ends_with($output,"\n")) $output .= "\n";
    // What a case prints is already in the run's log, and its last line can have no end.
    if (getenv('UNIT_REPORT_CASES')) $output = "\nBATCH {$batch['index']}\n".$output;
    // The pools share the run's log, which `cargo laravel-test` shows as it grows.
    // Each batch's output stays in one piece for the result reader.
    $queue = getenv('UNIT_SUITE_QUEUE');
    $lock = $queue ? fopen("$queue/output.lock",'c') : null;
    if ($lock) flock($lock,LOCK_EX);
    fwrite(STDERR,$output);
    if ($lock) fclose($lock);
    fclose($batch['log']);
    if (isset($batch['record'])) file_put_contents($batch['record'],(string)((hrtime(true)-$batch['start'])/1e9));
    return $success;
}

// The forked child of one slot: every case of a reusable batch, or a single case.
function serveSlot($in, $out, array $batch, string $bootstrap, int $slot): never
{
    try {
        ['index'=>$index,'bindings'=>$bindings,'reuse'=>$reuse] = $batch;
        $command = fgets($in,64);
        if (!preg_match("/^keep $index (case_[a-z0-9_]+)\\n$/D",(string)$command,$match)) {
            throw new \RuntimeException('Expected a named test case');
        }
        caseClock($match[1]);
        // Before the functions that the case registers for the end: they can hang, and the pool does not see that
        // end while a program that the case left has this process's connections.
        $process = getmypid();
        $crashed = false;
        register_shutdown_function(static function () use ($process,&$crashed): void {
            if (getmypid()===$process && !$crashed) caseClock('exit');
        });
        $reuse = $reuse && !isset($batch['alone'][$match[1]]);
        if ($reuse) KeptClasses::watch((string)getenv('UNIT_SUITE_QUEUE'));
        $temp = Suite::useOwnTemporaryDirectory();
        Suite::$sharedBatch = $reuse;
        putenv("UNIT_OCTANE_SLOT=$slot");
        putenv('UNIT_CASE_LIMITS='.($batch['limits'] ?? '[]'));
        [$worker,$context,$spawn] = (static fn()=>require $bootstrap)();
        // A binary that sent such a case here would let it change the process of the cases after it.
        if ($reuse && !empty($batch['alone'])) $context = static function ($app, string $case, string $directory) use ($context,$batch) {
            if (isset($batch['alone'][$case])) throw new \LogicException("$case needs a process of its own");
            return $context ? $context($app,$case,$directory) : null;
        };
        if ($reuse) serveBatch($worker,[$in,$out],$bindings,$context,(string)$index,$match[1]);
        $private = $spawn && $spawn($match[1],dirname($bindings));
        if ($private && (Suite::config()['isolated']!=='fork' || Suite::fresh($match[1],dirname($bindings)))) {
            $task = proc_open([PHP_BINARY,'-d','memory_limit='.Suite::memoryLimit(),'-d','sys_temp_dir='.$temp,
                // PHP gives a child none of its own settings. The others of [ini] stay out: one case does not pay for a JIT.
                '-d','pcov.enabled='.(Suite::config()['ini']['pcov.enabled'] ?? '0'),
                '-d','disable_functions='.ini_get('disable_functions'),'-d','auto_prepend_file='.__DIR__.'/temporary.php',
                dirname(__DIR__).'/octane.php',
                '--task',$bootstrap,$bindings,$match[1]], [1=>['redirect',2],3=>$in,4=>$out],
                $unused,null,['UNIT_CASE_TEMP'=>$temp]+getenv());
            if (!$task) throw new \RuntimeException('Cannot start private task');
            fwrite($out,"isolated\n");
            // proc_close would give the number of a signal as if it were an exit code.
            for ($pause=1_000; ($end = proc_get_status($task))['running']; $pause = min($pause*2,10_000)) usleep($pause);
            // Then the file still names the case, for the line that says so.
            if (!($crashed = $end['signaled'])) caseClock(null);
            exit($end['signaled'] ? 128+$end['termsig'] : ($end['exitcode']===0 ? 0 : 1));
        }
        if ($private) define('UNIT_PRIVATE_TEMP',$temp);
        fwrite($out,"isolated\n");
        serveCase($worker,[$in,$out],$bindings,$context,false,$match[1]);
    } catch (\Throwable $e) {
        fwrite(STDERR,$e::class.(getenv('UNIT_SUITE_DETAILS')==='1' ? ': '.$e->getMessage() : ' (run suite test FILE to see the message)').PHP_EOL);
        exit(1);
    }
    exit(0);
}

// The test binary waits for the end of this connection, which a program that the case left running
// holds too: closing it here is not enough.
function closeSlot(array $child, bool $ok): void
{
    if ($ok && !$child['shared']) @fwrite($child['output'],"ok\n");
    @stream_socket_shutdown($child['output'],STREAM_SHUT_RDWR);
    fclose($child['output']);
}

// Whether the slot ended well, or null when it still runs and nobody asked to wait.
// $clock: the file of clock.php that names its case. There is none when the pool itself ended the slot.
function waitForSlot(int $pid, bool $wait = true, ?string $clock = null, $log = null): ?bool
{
    do {
        $done = pcntl_waitpid($pid,$status,$wait ? 0 : WNOHANG);
    } while ($done===-1 && pcntl_get_last_error()===PCNTL_EINTR);
    if ($done===0) return null;
    $own = $done===$pid && pcntl_wifsignaled($status);
    // A slot whose case had a PHP process of its own exits with 128 and the signal that ended it.
    $signal = $own ? pcntl_wtermsig($status) : ($done===$pid && pcntl_wifexited($status) ? pcntl_wexitstatus($status)-128 : 0);
    $state = $clock && $signal>0 ? @file_get_contents($clock) : false;
    $case = explode(' ',(string)$state)[0];
    // It can die before it writes there. The pool ends one with SIGKILL, after taking the file away.
    if ($state===false && $clock && $own && $signal!==SIGKILL) $state = '';
    // Any program can exit with more than 128: only that process of its own leaves the name of its case.
    if ($state!==false && ($own || !in_array($case,['','exit'],true))) {
        $case = match ($case) { '' => 'between', 'exit' => 'ending', default => $case };
        // What the process printed can lack the end of its line.
        fwrite(is_resource($log) ? $log : STDERR,"\nCRASHED $case ".signalName($signal)."\n");
    }
    if ($signal>0) {
        // Once for each pool: the results name every test that it stopped. That process of its own
        // shares its OPcache with no other.
        static $warned = false;
        $warning = $warned ? null : crashWarning($signal,PHP_VERSION,$own && ini_get('opcache.enable_cli') && !ini_get('opcache.file_cache_only'));
        if ($warning) $warned = (bool)fwrite(STDERR,"$warning\n");
    }
    return $done===$pid && pcntl_wifexited($status) && pcntl_wexitstatus($status)===0;
}
