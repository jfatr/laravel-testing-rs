<?php
// The steps in PHP; those in Rust are in crate/tests/steps.rs, by the same names. Prints how each one ended.
use App\Domain\Shipping\Parcel;
use App\Models\{Booking, Comment, Invoice, Listing, Membership, Order, OrderLine, Reaction, Seat, Ticket, User};
use App\Models\Billing\Invoice as Bill;
use App\Models\Tenant\{Project, User as Member};
use Illuminate\Support\Facades\DB;
use Modules\Blog\Models\Post;

require __DIR__.'/vendor/autoload.php';
(require __DIR__.'/bootstrap/app.php')->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
Carbon\CarbonImmutable::setTestNow('2026-03-31 10:20:30');
Carbon\Carbon::setTestNow('2026-03-31 10:20:30');

$steps = [
    'schemas'=>static function (): void {
        $user = User::factory()->create(['name'=>'Ana','email'=>'ana@example.org']);
        Invoice::factory()->for($user)->create();
        Bill::factory()->for($user)->create(['number'=>'B-2','total'=>'99.95']);
        Bill::factory()->settled()->create();
        check([1,1], [$user->invoices()->count(),$user->bills()->count()]);
    },
    'connections'=>static function (): void {
        $member = Member::factory()->create(['nick'=>'leo']);
        Project::factory()->named('Roof')->for($member, 'owner')->create();
        $project = Project::factory()->create();
        $project->update(['title'=>'Another']);
        check('leo', Project::query()->where('title', 'Roof')->sole()->owner->nick);
    },
    'tenants'=>static function (): void {
        if (DB::connection('tenant')->getDriverName()!=='pgsql') return;
        config(['database.connections.tenant.search_path'=>'tenant_b']);
        DB::purge('tenant');
        Project::factory()->named('Of b')->create();
        check(1, Project::query()->count());
        config(['database.connections.tenant.search_path'=>'tenant_a']);
        DB::purge('tenant');
        check(2, Project::query()->count());
    },
    'folders'=>static function (): void {
        Post::factory()->titled('Long')->create();
        Parcel::factory()->create(['weight'=>9]);
    },
    'morphs'=>static function (): void {
        $user = User::factory()->create(['name'=>'Eva','email'=>'eva@example.org']);
        $bill = Bill::factory()->for($user)->create(['number'=>'B-3']);
        $user->comments()->create(['body'=>'on a user']);
        $on = $bill->comments()->create(['body'=>'on a bill']);
        $user->reactions()->create(['kind'=>'like']);
        check('B-3', $on->fresh()->commentable->number);
        check('Eva', Reaction::query()->sole()->subject->name);
        check(2, Comment::query()->count());
    },
    'events'=>static function (): void {
        $order = Order::factory()->create();
        OrderLine::factory()->count(2)->for($order)->create();
        $order = $order->fresh();
        $order->update(['state'=>'paid']);
        $child = Order::factory()->create(['parent_id'=>$order->id,'state'=>'child','code'=>'C-1']);
        $order->delete();
        check(2, Order::onlyTrashed()->count());
        $order->restore();
        check(0, Order::onlyTrashed()->count());
        OrderLine::query()->firstOrFail()->delete();
        $child->fresh()->forceDelete();
        $order->fresh()->forceDelete();
    },
    'casts'=>static function (): void {
        Listing::factory()->create();
        Listing::factory()->cheap()->create();
    },
    'methods'=>static function (): void {
        $ticket = Ticket::factory()->create()->fresh();
        check([false,false,'#1 a-broken-lamp'], [$ticket->isClosed(),$ticket->urgent,$ticket->summary()]);
        $ticket->close('Ana');
        check([true,true,'T1 closed by Ana',1], [$ticket->isClosed(),$ticket->urgent,$ticket->summary('T'),$ticket->history()]);
        $ticket->update(['title'=>'Two Lamps','code'=>'y-1']);
        $ticket->claim('Eva');
        Ticket::factory()->create()->claim('Eva');
    },
    'factories'=>static function (): void {
        $user = User::factory()->create();
        Booking::factory()->create();
        Booking::factory()->enlarged(2)->create();
        Booking::factory()->enlarged(2)->enlarged(3)->special()->create();
        Booking::factory()->by($user)->create();
        check(2, User::query()->where('tier', 'free')->whereKey([$user->id, 1])->count());
        foreach (Booking::query()->get() as $one) check(1, preg_match('/^BK-[a-z]{2}\d{3}$/', $one->code));
    },
    'queries'=>static function (): void {
        $order = Order::factory()->create(['code'=>'Q-1']);
        foreach (['a','c','b'] as $note) OrderLine::factory()->for($order)->create(['note'=>$note]);
        check(['c','b','a'], $order->sortedLines->pluck('note')->all());
        check([5], $order->tags->map(static fn ($tag) => $tag->pivot->rank)->all());
        $one = Ticket::factory()->create(['title'=>'Red door','order_ref'=>(string)$order->id]);
        $two = Ticket::factory()->create(['title'=>'red Window','hits'=>4]);
        $two->close('Leo');
        check('Q-1', $one->order->code);
        check(null, $two->order);
        check([$two->id,$one->id], Ticket::query()->search(null, 2)->pluck('id')->all());
        check([$one->id], Ticket::query()->search('door')->pluck('id')->all());
        check([$two->id], Ticket::query()->noisy()->where('id', '>=', $one->id)->pluck('id')->all());
        check($two->id, Ticket::query()->logged('closed')->value('id'));
        check(null, Ticket::query()->logged('opened')->value('id'));
        // Another one of the row is gone in PHP once it is deleted.
        $line = OrderLine::query()->latest('id')->first();
        $order->delete();
        check(null, $line->fresh()->order);
    },
    'keys'=>static function (): void {
        Seat::query()->create(['flight'=>7,'place'=>'1A','passenger'=>'Ana']);
        Seat::query()->create(['flight'=>7,'place'=>'1B','passenger'=>'Leo']);
        $seat = Seat::query()->create(['flight'=>8,'place'=>'1A']);
        Seat::query()->where(['flight'=>$seat->flight,'place'=>$seat->place])->update(['passenger'=>'Eva']);
        Seat::query()->where(['flight'=>7,'place'=>'1B'])->delete();
        $membership = Membership::factory()->create(['level'=>'owner']);
        Membership::query()->where('user_id', $membership->user_id)->where('team', $membership->team)->update(['level'=>'admin']);
    },
    'key refused'=>static function (): void {
        // Eloquent would change every seat, and Rust refuses: neither does it here.
    },
];

function check(mixed $expected, mixed $found): void
{
    if ($expected!==$found) throw new LogicException('expected '.json_encode($expected).' and found '.json_encode($found));
}

$only = array_slice($argv, 1);
$ended = [];
foreach ($steps as $name=>$step) {
    if ($only && !in_array($name, $only, true)) continue;
    try { $step(); $ended[$name] = 'ok'; } catch (LogicException $e) { throw new RuntimeException("$name: {$e->getMessage()}"); } catch (Throwable $e) { $ended[$name] = 'fails'; fwrite(STDERR, "$name: ".strtok($e->getMessage(), "\n")."\n"); }
}
ksort($ended);
echo json_encode($ended, JSON_PRETTY_PRINT), "\n";
