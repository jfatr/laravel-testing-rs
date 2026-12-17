<?php
declare(strict_types=1);

namespace PestRustUnit;

// One parent watches idle sockets. An active child owns the only reader for
// its slot. A notification socket reaches EOF on both normal and fatal exits.
function runPoolBatch(string $dir, int $slots, string $binary, int $index, string $bindings, string $bootstrap, bool $reuse, int $offset=0): bool
{
    $listeners = $watch = $children = $outputs = [];
    $success = true;
    $process = null;
    try {
        for ($i=0;$i<$slots;++$i) {
            $socket = "$dir/$i.sock";
            $listeners[$i] = stream_socket_server("unix://$socket",$error,$message);
            if (!$listeners[$i]) throw new \RuntimeException("Cannot listen on worker socket: $message");
        }
        $watch = $listeners;
        putenv("UNIT_OCTANE_SUITE=$index");
        putenv('UNIT_OCTANE_CHANNELS=1');
        if (getenv('UNIT_REPORT_CASES')) fwrite(STDERR,"BATCH $index\n");
        $process = proc_open([realpath($binary),"--test-threads=$slots"],[3=>['pipe','w']],$pipes);
        if (!$process) throw new \RuntimeException('Cannot start test binary');
        $watch[$slots] = $pipes[3];
        while (true) {
            $read = $watch;
            $write = $except = null;
            if (stream_select($read,$write,$except,null)===false) throw new \RuntimeException('Cannot monitor workers');
            foreach ($read as $i=>$stream) {
                if ($i===$slots) break 2;
                if (isset($children[$i])) {
                    $ok = waitForSlot($children[$i]);
                    unset($children[$i]);
                    if (!$ok) $success = false;
                    fclose($watch[$i]);
                    $watch[$i] = $listeners[$i];
                    if (isset($outputs[$i])) {
                        if ($ok) @fwrite($outputs[$i],"ok\n");
                        fclose($outputs[$i]);
                        unset($outputs[$i]);
                    }
                    continue;
                }
                $in = $out = stream_socket_accept($stream,0);
                if (!$in) throw new \RuntimeException('Cannot accept worker connection');
                [$watch[$i],$notify] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
                $pid = pcntl_fork();
                if ($pid<0) throw new \RuntimeException('Cannot fork test worker');
                if (!$pid) {
                    foreach ($listeners as $fd) fclose($fd);
                    foreach ($watch as $fd) if (is_resource($fd)) fclose($fd);
                    foreach ($outputs as $fd) fclose($fd);
                    try {
                        $command = fgets($in,64);
                        if (!preg_match("/^keep $index (case_[a-z0-9_]+)\\n$/D",(string)$command,$match)) {
                            throw new \RuntimeException('Expected a named test case');
                        }
                        Suite::$sharedBatch = $reuse;
                        putenv('UNIT_OCTANE_SLOT='.($offset+$i+1));
                        [$worker,$context,$spawn] = (static fn()=>require $bootstrap)();
                        if ($reuse) serveBatch($worker,[$in,$out],$bindings,$context,(string)$index,$match[1]);
                        $private = $spawn && $spawn($match[1],dirname($bindings));
                        if ($private && Suite::config()['isolated']==='fork') {
                            // A fork of the booted slot, with its own temporary directory.
                            $temp = realpath(sys_get_temp_dir()).'/unit-'.bin2hex(random_bytes(12));
                            if (!mkdir($temp,0700)) throw new \RuntimeException('Cannot create private case directory');
                            define('UNIT_PRIVATE_TEMP',$temp);
                            // serveCase exits the child.
                            register_shutdown_function(static fn()=>(new \Illuminate\Filesystem\Filesystem)->deleteDirectory($temp));
                            fwrite($out,"isolated\n");
                            serveCase($worker,[$in,$out],$bindings,$context,false,$match[1]);
                            exit(0);
                        }
                        if ($private) {
                            $temp = realpath(sys_get_temp_dir()).'/unit-'.bin2hex(random_bytes(12));
                            if (!mkdir($temp,0700)) throw new \RuntimeException('Cannot create private case directory');
                            try {
                                $task = proc_open([PHP_BINARY,'-d','memory_limit='.Suite::memoryLimit(),'-d','sys_temp_dir='.$temp,dirname(__DIR__).'/octane.php',
                                    '--task',$bootstrap,$bindings,$match[1]], [1=>['redirect',2],3=>$in,4=>$out],
                                    $unused,null,['UNIT_CASE_TEMP'=>$temp]+getenv());
                                if (!$task) throw new \RuntimeException('Cannot start private task');
                                fwrite($out,"isolated\n");
                                $status = proc_close($task);
                            } finally {
                                (new \Illuminate\Filesystem\Filesystem)->deleteDirectory($temp);
                            }
                            exit($status===0 ? 0 : 1);
                        }
                        fwrite($out,"isolated\n");
                        serveCase($worker,[$in,$out],$bindings,$context,false,$match[1]);
                    } catch (\Throwable $e) {
                        fwrite(STDERR,$e::class.': '.$e->getMessage().PHP_EOL);
                        exit(1);
                    }
                }
                $children[$i] = $pid;
                fclose($notify);
                if ($reuse) fclose($out);
                else $outputs[$i] = $out;
            }
        }
        $success = proc_close($process)===0 && $success;
        $process = null;
    } finally {
        if (is_resource($process)) {
            proc_terminate($process);
            proc_close($process);
        }
        foreach ($watch as $fd) if (is_resource($fd)) fclose($fd);
        foreach ($listeners as $i=>$fd) {
            if (is_resource($fd)) fclose($fd);
            unlink("$dir/$i.sock");
        }
        foreach ($outputs as $fd) fclose($fd);
        foreach ($children as $pid) if (!waitForSlot($pid)) $success = false;
    }
    return $success;
}

function waitForSlot(int $pid): bool
{
    do {
        $done = pcntl_waitpid($pid,$status);
    } while ($done===-1 && pcntl_get_last_error()===PCNTL_EINTR);
    return $done===$pid && pcntl_wifexited($status) && pcntl_wexitstatus($status)===0;
}
