#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
export AUTOLOAD_PATH="${1:?Supply an absolute Composer autoload path with Laravel and Mockery}"
export UNIT_BOOTSTRAP="$dest/boot.php"
cat > "$dest/boot.php" <<'PHP'
<?php
namespace App;
use Illuminate\Support\Facades\{Bus, Event, Http, Queue, Mail, Notification};
use Illuminate\Support\Testing\Fakes\{BusFake, EventFake, QueueFake, MailFake, NotificationFake};
require getenv('AUTOLOAD_PATH');
final class Item { public function __construct(public int $id) {} }
Bus::swap(new BusFake(\Mockery::mock(\Illuminate\Contracts\Bus\QueueingDispatcher::class)));
Event::swap(new EventFake(new \Illuminate\Events\Dispatcher()));
Queue::swap(new QueueFake(new \Illuminate\Container\Container()));
Mail::swap(new MailFake(\Mockery::mock(\Illuminate\Mail\MailManager::class,['getDefaultDriver'=>'array'])));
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
    Queue::assertNothingPushed();
    Queue::push($job);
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
for n in 0 2; do
    sed "s/assertSentCount(1)/assertSentCount($n)/" "$dest/example.php" > "$dest/bad$n.php"
    if (set -e; run_case "bad$n") > "$dest/log" 2>&1; then exit 1; fi
    grep -q 'assertSentCount at PHP line' "$dest/log"
done
