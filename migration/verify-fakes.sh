#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply an absolute Composer autoload path with Laravel and Mockery}"
# An optional separate PHPUnit autoloader runs the public fixtures without Mockery.
export FIXTURE_PHPUNIT="${2:-}"
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$dest/boot.php" <<'PHP'
<?php
namespace App;
use Illuminate\Support\Facades\{Bus, Event, Http, Queue, Mail, Notification};
use Illuminate\Support\Testing\Fakes\{BusFake, EventFake, QueueFake, MailFake, NotificationFake};
require getenv('AUTOLOAD_PATH');
if (getenv('FIXTURE_PHPUNIT')) require getenv('FIXTURE_PHPUNIT');
final class SampleResponse {
    public static function make(int $status): \Illuminate\Testing\TestResponse {
        return new \Illuminate\Testing\TestResponse(new \Illuminate\Http\Response('', $status));
    }
}
final class Rule {
    public static function assertPositive(int $n): int {
        if ($n < 1) throw new \DomainException('expected positive');
        return $n;
    }
}
final class SampleDisk extends \Illuminate\Filesystem\FilesystemAdapter {
    public function __construct() {}
    public function exists($path): bool { return $path==='present'; }
    public function get($path): string { return 'sample'; }
}
final class SampleJob { use \Illuminate\Queue\InteractsWithQueue; }
final class Item { public function __construct(public int $id) {} }
$container = new \Illuminate\Container\Container();
$container->instance('config',new \Illuminate\Config\Repository(['mail'=>['default'=>'array']]));
Bus::swap(new BusFake(new \Illuminate\Bus\Dispatcher($container)));
Event::swap(new EventFake(new \Illuminate\Events\Dispatcher()));
Queue::swap(new QueueFake(new \Illuminate\Container\Container()));
Mail::swap(new MailFake(new \Illuminate\Mail\MailManager($container)));
Notification::swap(new NotificationFake());
Http::swap(new \Illuminate\Http\Client\Factory());
Http::record();
PHP
cat > "$dest/example.php" <<'PHP'
<?php
use App\Item;
use Illuminate\Support\Facades\{Bus, Event, Http, Queue, Mail, Notification};
test('recorded operations',function () {
    $job = new Item(4);
    expect($job)->toBeInstanceOf(Item::class)->not->toBeInstanceOf(DateTime::class);
    Bus::assertNothingBatched();
    Bus::assertBatchCount(0);
    Mail::assertQueuedCount(0);
    Bus::assertNothingDispatched();
    Event::assertNothingDispatched();
    Mail::assertNothingSent();
    Mail::assertNothingQueued();
    Queue::assertNothingPushed();
    Queue::push($job);
    Queue::assertCount(1);
    Queue::assertPushed(Item::class,fn(Item $item)=>$item->id===4);
    Queue::assertPushedTimes(Item::class,1);
    Event::dispatch($job);
    Event::assertDispatched(Item::class);
    Bus::dispatchSync($job);
    Bus::dispatchAfterResponse($job);
    Bus::assertDispatchedTimes(Item::class,2);
    Bus::assertDispatched(Item::class,fn(Item $item)=>$item->id===4);
    Notification::assertNothingSent();
    Mail::assertNotSent(Item::class);
    Http::assertNothingSent();
    Http::recordRequestResponsePair($job,null);
    Http::assertSent(fn($request)=>$request->id===4);
    Http::assertNotSent(fn($request)=>$request->id===5);
    Http::assertSentCount(1);
});
PHP
run_case() {
    php migration/unit.php "$dest/$1.php" "$dest/$1"
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
    "$dest/$1/run"
}
run_case example
cat > "$dest/ranges.php" <<'PHP'
<?php
use App\SampleResponse;
test('successful limits',function(){
    SampleResponse::make(200)->assertSuccessful()->assertOk();
    SampleResponse::make(299)->assertSuccessful();
});
test('client limits',function(){
    SampleResponse::make(400)->assertClientError()->assertBadRequest();
    SampleResponse::make(499)->assertClientError();
});
test('server limits',function(){
    SampleResponse::make(500)->assertServerError()->assertInternalServerError();
    SampleResponse::make(599)->assertServerError();
});
PHP
run_case ranges
cat > "$dest/outside.php" <<'PHP'
<?php
use App\SampleResponse;
test('below success',function(){ SampleResponse::make(199)->assertSuccessful(); });
test('above success',function(){ SampleResponse::make(300)->assertSuccessful(); });
test('below client',function(){ SampleResponse::make(399)->assertClientError(); });
test('above client',function(){ SampleResponse::make(500)->assertClientError(); });
test('below server',function(){ SampleResponse::make(499)->assertServerError(); });
PHP
if (set -e; run_case outside) > "$dest/ranges.log" 2>&1; then exit 1; fi
grep -q '0 passed; 5 failed' "$dest/ranges.log"
for method in assertSuccessful assertClientError assertServerError; do
    grep -q "$method at PHP line" "$dest/ranges.log"
done
cat > "$dest/job.php" <<'PHP'
<?php
use App\SampleJob;
test('queue interactions',function(){
    $job = (new SampleJob)->withFakeQueueInteractions();
    $job->release(10);
    $job->assertNotFailed()->assertReleased(10)->assertNotDeleted();
});
PHP
run_case job
cat > "$dest/disk.php" <<'PHP'
<?php
use App\SampleDisk;
test('storage paths',function(){
    $disk = new SampleDisk;
    $disk->assertExists(['present'],'sample')->assertMissing('absent');
});
PHP
run_case disk
cat > "$dest/each.php" <<'PHP'
<?php
use App\Rule;
test('collection callbacks',function(){
    $rows = collect([2,4,6]);
    $rows->each(fn ($value)=>expect($value)->toBeGreaterThan(1));
});
test('application guard',function(){
    $validate = Rule::assertPositive(...);
    expect($validate(2))->toBe(2);
    expect(fn()=>Rule::assertPositive(0))->toThrow(DomainException::class);
});
test('chained assignments',function(){
    $items = [];
    $items[] = $n = 9;
    expect($items[0])->toBe($n);
    expect($n)->toBe(9);
});
PHP
run_case each
sed -e 's/2,4,6/2,0,6/' -e 's/assertPositive(0)/assertPositive(1)/' -e 's/toBe(9)/toBe(8)/' "$dest/each.php" > "$dest/wrongEach.php"
if (set -e; run_case wrongEach) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 3 failed' "$dest/log"
cat > "$dest/guard.php" <<'PHP'
<?php
use App\Rule;
test('no assertion',function(){ Rule::assertPositive(2); });
PHP
status=0
php migration/unit.php "$dest/guard.php" "$dest/guard" || status=$?
test "$status" = 2
test ! -f "$dest/guard/tests.rs"
sed "s/assertMissing('absent')/assertMissing('present')/" "$dest/disk.php" > "$dest/missing.php"
if (set -e; run_case missing) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 1 failed' "$dest/log"
sed 's/assertReleased(10)/assertReleased(12)/' "$dest/job.php" > "$dest/delay.php"
if (set -e; run_case delay) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 1 failed' "$dest/log"
sed '/Bus::dispatchSync($job);/a\
    Bus::assertNothingDispatched();
' "$dest/example.php" > "$dest/unexpected.php"
if (set -e; run_case unexpected) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 1 failed' "$dest/log"
for n in 0 2; do
    sed "s/assertSentCount(1)/assertSentCount($n)/" "$dest/example.php" > "$dest/bad$n.php"
    if (set -e; run_case "bad$n") > "$dest/log" 2>&1; then exit 1; fi
    grep -q 'assertSentCount at PHP line' "$dest/log"
done
# The remaining notification fixtures also exercise a Mockery facade spy.
if [[ -n "$FIXTURE_PHPUNIT" ]]; then exit 0; fi
cat >> "$dest/boot.php" <<'PHP'
final class Recipient {
    public function getKey(): int { return 12; }
}
final class Notice extends \Illuminate\Notifications\Notification {
    public function via($recipient): array { return ['mail']; }
}
\Illuminate\Support\Facades\Log::swap(\Mockery::spy());
PHP
cat > "$dest/notices.php" <<'PHP'
<?php
use App\{Recipient, Notice};
use Illuminate\Notifications\AnonymousNotifiable;
use Illuminate\Support\Facades\{Notification, Log};
test('recipients and filters',function () {
    $recipient = new Recipient;
    Notification::send($recipient,new Notice);
    Notification::assertSentTo($recipient,Notice::class);
    Notification::assertSentToOnce($recipient,Notice::class);
    Notification::assertNotSentTo($recipient,Notice::class,fn($notice,$channels)=>in_array('sms',$channels));
    Notification::assertSentTo($recipient,fn(Notice $notice,$channels)=>in_array('mail',$channels));
    Notification::assertCount(1);
});
test('on-demand callback shares local state',function () {
    Notification::send(new AnonymousNotifiable,new Notice);
    $found = [];
    Notification::assertSentOnDemand(function (Notice $notice,$channels) use (&$found) {
        $found = $channels;
        return true;
    });
    expect($found)->toBe(['mail']);
    Notification::assertSentOnDemandTimes(Notice::class,1);
});
test('facade spy',function () {
    Log::info('saved');
    Log::shouldHaveReceived('info')->once()->with('saved');
    Log::shouldNotHaveReceived('error');
});
PHP
run_case notices
sed -e 's/assertCount(1)/assertCount(2)/' -e 's/Notice::class,1/Notice::class,2/' -e "s/with('saved')/with('other')/" "$dest/notices.php" > "$dest/wrong.php"
if (set -e; run_case wrong) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 3 failed' "$dest/log"

cat > "$dest/dynamic-boot.php" <<'PHP'
<?php
namespace Tests\Support\Payloads;
final class Sample {
    public function withCount(int $n): static { $this->count = $n; return $this; }
    public int $count = 0;
}
namespace App;
require getenv('AUTOLOAD_PATH');
if (getenv('FIXTURE_PHPUNIT')) require getenv('FIXTURE_PHPUNIT');
final class SampleModel extends \Illuminate\Database\Eloquent\Model {}
final class SampleScope implements \Illuminate\Database\Eloquent\Scope {
    public function apply(\Illuminate\Database\Eloquent\Builder $builder, \Illuminate\Database\Eloquent\Model $model): void {}
}
enum Flag {
    case On;
    public function enabled(): bool { return $this === self::On; }
}
PHP
export UNIT_BOOTSTRAP="$dest/dynamic-boot.php"
cat > "$dest/dynamic.php" <<'PHP'
<?php
use App\{SampleModel,SampleScope,Flag};
use Tests\Support\Payloads\Sample;
test('runtime model scope',function(){
    $model = SampleModel::class;
    $scope = SampleScope::class;
    $model::addGlobalScope(new $scope());
    expect(SampleModel::hasGlobalScope($scope))->toBeTrue();
});
test('payload builder and predicate',function(){
    $method = 'withCount';
    $builder = new Sample;
    $builder = $builder->$method(3);
    expect($builder->count)->toBe(3);
    $flag = Flag::On;
    $predicate = 'enabled';
    expect($flag->{$predicate}())->toBeTrue();
});
PHP
run_case dynamic
sed -e 's/ = SampleScope::class/ = SampleModel::class/' -e "s/'withCount'/'missing'/" "$dest/dynamic.php" > "$dest/invalid.php"
if (set -e; run_case invalid) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 2 failed' "$dest/log"
grep -q 'Expected an application model scope' "$dest/log"
grep -q 'Unknown test payload option' "$dest/log"
if php -r 'require getenv("AUTOLOAD_PATH"); exit(class_exists(\Illuminate\Support\Testing\Fakes\ExceptionHandlerFake::class) && class_exists(\Illuminate\Process\Factory::class) ? 0 : 1);'; then
cat >> "$dest/dynamic-boot.php" <<'PHP'
final class ReportedSamples extends \Illuminate\Support\Testing\Fakes\ExceptionHandlerFake {
    public function __construct() { $this->reported = [new \DomainException('sample')]; }
}
\Illuminate\Support\Facades\Exceptions::swap(new ReportedSamples);
\Illuminate\Support\Facades\Process::swap((new \Illuminate\Process\Factory)->fake());
PHP
cat > "$dest/reported.php" <<'PHP'
<?php
use Illuminate\Support\Facades\{Exceptions, Process};
test('typed exception matching',function(){
    Exceptions::assertReportedCount(1);
    Exceptions::assertReported(fn(DomainException $ex) => $ex->getMessage() === 'sample');
    Process::assertNothingRan();
});
PHP
run_case reported
sed "s/'sample'/'other'/" "$dest/reported.php" > "$dest/mismatch.php"
if (set -e; run_case mismatch) > "$dest/log" 2>&1; then exit 1; fi
grep -q '0 passed; 1 failed' "$dest/log"
fi
