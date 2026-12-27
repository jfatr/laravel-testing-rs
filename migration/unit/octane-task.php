<?php
declare(strict_types=1);

namespace PestRustUnit;

use Illuminate\Container\Container;
use Illuminate\Support\Facades\Facade;
use Laravel\Octane\Worker;
use Laravel\Octane\Swoole\TaskResult;
use RuntimeException;

// Optionally pair a test context with its teardown. Run teardown in the
// task, after the adapter releases its handles and before acknowledging success.
final class OctaneCase
{
    public function __construct(public readonly object $test, public readonly \Closure $close) {}
}

// One boot per slot. Only fork a single-threaded CLI process with no live
// external connections. By default the child lives for exactly one case.
// --reuse is for audited cases that can safely share application statics.
function serveCase(Worker $worker, $stream, string $bindings, ?\Closure $context, bool $reuse, string $case): void
{
    $scope = null;
    $run = static function () use ($stream,$bindings,$context,$reuse,$case,&$scope) {
        if ($reuse && app()->bound('config')) app()->instance('config',clone app('config'));
        $octaneStream = $stream;
        $profile = $case!=='' && getenv('UNIT_PROFILE_CASES')==='1';
        if ($profile) $start = hrtime(true);
        $scope = $context ? $context(app(),$case,dirname($bindings)) : null;
        if ($profile) $ready = hrtime(true);
        $octaneContext = $scope instanceof OctaneCase ? $scope->test : $scope;
        try {
            if ($reuse) {
                $reuseSession = true;
                require_once $bindings;
                runSession($stream,$octaneContext,true);
            } else {
                require $bindings;
            }
        } finally {
            if ($profile) $done = hrtime(true);
            if ($scope instanceof OctaneCase) ($scope->close)();
            if ($profile) {
                // Raw nanoseconds are locale independent. Session includes IPC and callbacks.
                fprintf(STDERR,"PROFILE %s %d %d %d\n",$case,$ready-$start,$done-$ready,hrtime(true)-$done);
            }
        }
    };
    $first = null;
    try {
        $result = $worker->handleTask(static function () use ($worker,$run,&$scope,&$first) {
            $sandbox = app();
            // The end of a case can still run code of the test: a destructor, a stream wrapper. It belongs
            // to the task, whose application Octane drops. The teardown can leave another one current.
            $steps = (static function () use ($worker,$run,$sandbox,&$scope,&$first): \Generator {
                yield $run;
                yield static function () use ($sandbox): void {
                    Container::setInstance($sandbox);
                    Facade::setFacadeApplication($sandbox);
                    Facade::clearResolvedInstances();
                };
                yield static function () use (&$scope): void { $scope = null; };
                if (function_exists(__NAMESPACE__.'\endSteps')) yield from endSteps(!$first,$sandbox,$worker->application());
                yield Facade::clearResolvedInstances(...);
            })();
            foreach ($steps as $step) {
                try {
                    $step();
                } catch (\Throwable $error) {
                    if ($first) secondary($error);
                    else $first = $error;
                }
            }
            if ($first) throw $first;
            return true;
        });
    } catch (\Throwable $error) {
        // Octane drops the application of the task out of its own error handling.
        if (!$first) throw $error;
        secondary($error);
        throw $first;
    }
    if (!$result instanceof TaskResult || $result->result !== true) {
        if ($result instanceof \Laravel\Octane\Exceptions\TaskExceptionResult) throw $result->getOriginal();
        throw new RuntimeException('Unexpected Octane task result');
    }
    if (!$reuse) {
        acknowledge($stream);
        exit(0);
    }
}

// A case has one error: the first. What fails after it is printed, and does not hide it.
function secondary(\Throwable $error): void
{
    fwrite(STDERR,'The cleanup of the failed case failed too. '.$error::class.(getenv('UNIT_SUITE_DETAILS')==='1' ? ': '.$error->getMessage() : ' (run suite test FILE or set UNIT_SUITE_DETAILS=1 for manual Octane runs to see the message)').PHP_EOL);
}

// Rust serves closures until this frame, then closes its end. Wait for that: the supervisor opens
// the same FIFO for the next case. macOS can miss that end in a blocked read, so look again.
function acknowledge(array $stream): void
{
    [$in,$out] = $stream;
    stream_set_blocking($in,false);
    fwrite($out,"done\n");
    while (true) {
        while (fgets($in) !== false);
        if (feof($in)) return;
        $read = [$in];
        $write = $except = null;
        @stream_select($read,$write,$except,0,5000);
    }
}

// Only one binary owns a persistent channel. When Rust exits, EOF retires
// the child along with all PHP definitions, statics and generated bindings.
// What the cases leave in memory adds up, and the limit would fail whichever case reaches it: once they
// keep half of what was free, the child ends after a case, and the next one gets a new child. Not over
// FIFOs: the next case could open the one that this child has not closed yet.
function serveBatch(Worker $worker, array $streams, string $bindings, ?\Closure $context, string $suite, string $case): never
{
    [$in,$out] = $streams;
    fwrite($out,"reuse\n");
    $limit = ini_parse_quantity((string)ini_get('memory_limit'));
    $most = $limit>0 && $in===$out ? intdiv(memory_get_usage()+$limit,2) : PHP_INT_MAX;
    while (true) {
        serveReusableCase($worker,$streams,$bindings,$context,$case);
        if (function_exists(__NAMESPACE__.'\caseClock')) caseClock(null);
        if (memory_get_usage()>$most) {
            gc_collect_cycles();
            if (memory_get_usage()>$most) {
                fwrite($out,"done\nok\n");
                exit(0);
            }
        }
        fwrite($out,"done\nready\n");
        $next = fgets($in,64);
        if ($next===false) exit(0);
        if (!preg_match('/^keep ([0-9]+) (case_[a-z0-9_]+)\n$/D',$next,$parsed) || $parsed[1]!==$suite) {
            throw new RuntimeException('Invalid batch case');
        }
        $case = $parsed[2];
    }
}

function serveReusableCase(Worker $worker, array $streams, string $bindings, ?\Closure $context, string $case): void
{
    $timezone = date_default_timezone_get();
    $folder = getcwd();
    $buffers = ob_get_level();
    serveCase($worker,$streams,$bindings,$context,true,$case);
    date_default_timezone_set($timezone);
    // PHPUnit closes the output buffers that a test left open.
    while (ob_get_level()>$buffers && @ob_end_clean());
    if ($folder!==false && getcwd()!==$folder && !chdir($folder)) throw new RuntimeException("Cannot return to $folder");
    error_clear_last();
    if (class_exists(\Carbon\Carbon::class,false)) \Carbon\Carbon::setTestNow();
}
