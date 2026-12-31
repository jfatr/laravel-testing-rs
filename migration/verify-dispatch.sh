#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply an absolute Composer autoload path with Laravel and PHPUnit}"
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
namespace App\Jobs;
require getenv('AUTOLOAD_PATH');
use Illuminate\Container\Container;
use Illuminate\Contracts\Bus\Dispatcher;
use Illuminate\Foundation\Bus\Dispatchable;
use Illuminate\Bus\Queueable;
use Illuminate\Contracts\Queue\ShouldQueue;
final class Log { public static array $seen = []; }
final class Ship implements ShouldQueue {
    use Dispatchable, Queueable;
    public function __construct(public string $id) {}
}
final class Sender {
    public function dispatch(string $id): \Illuminate\Foundation\Bus\PendingDispatch
    {
        return Ship::dispatch($id)->onQueue('high');
    }
}
final class Recorder implements Dispatcher {
    public function dispatch($job) {
        if ($job->id === 'broken') throw new \RuntimeException('queue unavailable');
        Log::$seen[] = $job->id.':'.($job->queue ?? 'default').':'.($job->delay ?? 0);
    }
    public function dispatchSync($job, $handler = null) { $this->dispatch($job); }
    public function dispatchNow($job, $handler = null) { $this->dispatch($job); }
    public function dispatchAfterResponse($job, $handler = null) { $this->dispatch($job); }
    public function chain($jobs = null) { throw new \LogicException; }
    public function hasCommandHandler($job) { return false; }
    public function getCommandHandler($job) { return false; }
    public function pipeThrough(array $pipes) { return $this; }
    public function map(array $map) { return $this; }
}
Container::setInstance($app = new Container);
$app->instance(Dispatcher::class, new Recorder);
Log::$seen = [];
return new class('dispatches') extends \PHPUnit\Framework\TestCase {
    public function seen(): array { return Log::$seen; }
    public function sender(): Sender { return new Sender; }
};
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Jobs\Ship;
test('plain', function () {
    Ship::dispatch('a');
    expect($this->seen())->toBe(['a:default:0']);
});
test('named argument', function () {
    Ship::dispatch(id: 'a');
    expect($this->seen())->toBe(['a:default:0']);
});
test('chained', function () {
    Ship::dispatch('a')->onQueue('high');
    expect($this->seen())->toBe(['a:high:0']);
});
test('longer chain', function () {
    Ship::dispatch('a')->onQueue('high')->delay(5);
    expect($this->seen())->toBe(['a:high:5']);
});
test('conditional', function () {
    Ship::dispatchIf(true, 'a');
    Ship::dispatchUnless(true, 'b');
    expect($this->seen())->toBe(['a:default:0']);
});
test('helper', function () {
    dispatch(new Ship('a'));
    expect($this->seen())->toBe(['a:default:0']);
});
test('chained helper', function () {
    dispatch(new Ship('a'))->onQueue('high')->delay(5);
    expect($this->seen())->toBe(['a:high:5']);
});
test('discarded instance dispatch runs before the next assertion', function () {
    $sender = $this->sender();
    $sender->dispatch('a');
    expect($this->seen())->toBe(['a:high:0']);
});
test('stored until released', function () {
    $pending = Ship::dispatch('a');
    expect($this->seen())->toBe([]);
    $pending->onQueue('high');
});
test('order', function () {
    Ship::dispatch('a')->onQueue('high');
    Ship::dispatch('b');
    expect($this->seen())->toBe(['a:high:0', 'b:default:0']);
});
PHP
php migration/unit.php "$dest/example.php" "$dest/example" || { cat "$dest/example/report.json"; exit 1; }
rustc --edition 2021 --test -D warnings "$dest/example/tests.rs" -o "$dest/example/run"
"$dest/example/run"
# The same assertions must still fail when the job never reaches the queue.
sed -E "s/:(default|high):/:other:/g" "$dest/example.php" > "$dest/bad.php"
php migration/unit.php "$dest/bad.php" "$dest/bad"
rustc --edition 2021 --test -D warnings "$dest/bad/tests.rs" -o "$dest/bad/run"
if "$dest/bad/run" > "$dest/log" 2>&1; then exit 1; fi
grep -q '1 passed; 9 failed' "$dest/log"
