<?php
declare(strict_types=1);

namespace PestRustUnit;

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
    $result = $worker->handleTask(static function () use ($stream,$bindings,$context,$reuse,$case) {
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

// Only one binary owns a persistent channel. When Rust exits, EOF retires
// the child along with all PHP definitions, statics and generated bindings.
function serveBatch(Worker $worker, array $streams, string $bindings, ?\Closure $context, string $suite, string $case): never
{
    [$in,$out] = $streams;
    fwrite($out,"reuse\n");
    while (true) {
        serveReusableCase($worker,$streams,$bindings,$context,$case);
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
    serveCase($worker,$streams,$bindings,$context,true,$case);
    date_default_timezone_set($timezone);
    if (class_exists(\Carbon\Carbon::class,false)) \Carbon\Carbon::setTestNow();
}
