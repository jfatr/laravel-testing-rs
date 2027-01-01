<?php
// The steps in PHP; those in Rust are in crate/tests/steps.rs, by the same names. Prints how each one ended.
use App\Domain\Shipping\Parcel;
use App\Models\{Booking, Comment, Invoice, Listing, Membership, Order, OrderLine, Reaction, Seat, Ticket, Trail, User};
use App\Models\Billing\Invoice as Bill;
use App\Enums\Tier;
use App\Models\Edge\{Chore, Clocked, Configured, Dated, EmptyLabel, Pairing, Shaped, Sheltered, Stripped, TextCut, Ticking, ABadge, ABag, ABlank, ABorn, AChild, ADue, AGuest, AHeed, AHost, AKin, AShout, ATagged, ALodger, ALooked, AEarly, ARenamed, AMarked, AOwner, APair, APaired, APriced, ASeam, ASum, ATag, ATied, ATwice, AUnit, Basket, Binned, BinnedAsker, Coded, Coin, Door, Egg, EmptyId, HalvedGiver, Knob, Leaf, LoadEnds, Mark, Near, NullCasted, NullGiver, Pa, Plant, Plot, Preset, ProbeCached, ProbeCastCreate, ProbeCastWrite, ProbeFlat, ProbeHash, ProbeNewAttribute, ProbeNull, ProbeNumber, ProbeNumerify, ProbeOrder, ProbeRound, ProbeScopes, ProbeTrashed, ProbeUniqid, Returned, Rock, ShoutConstant, Site, Slugged, Stone, Tally, TwiceMutated, Undead, UniqueShape, UnsetEnds, ZPet};
use App\Models\Tenant\{Project, User as Member};
use Domain\Rooted;
use Illuminate\Support\Facades\DB;
use Modules\Blog\Models\Post;

require __DIR__.'/vendor/autoload.php';
(require __DIR__.'/bootstrap/app.php')->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
// The same moment whatever the clock of the application.
$now = Carbon\CarbonImmutable::parse('2026-03-31 10:20:30', 'UTC')->setTimezone(config('app.timezone'));
Carbon\CarbonImmutable::setTestNow($now);
Carbon\Carbon::setTestNow($now);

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
    'strays'=>static function (): void {
        // The same keys on both connections.
        $here = Plot::query()->create(['name'=>'one']); Plot::query()->create(['name'=>'two']);
        $mark = Mark::query()->create(['name'=>'mark']);
        $site = Site::query()->create(['name'=>'site']);
        $one = $site->plots()->create(['name'=>'one']); $two = $site->plots()->create(['name'=>'two']);
        $one->tend(); $one->join($mark->id, 5); $here->join($mark->id, 6);
        check([1,1], [$one->mixed()->newPivotQuery()->count(),$here->mixed()->newPivotQuery()->count()]);
        $site->close();
        $two->plants()->first()->rename();
        $gone = $site->plots()->orderByDesc('id')->first(); $gone->delete();
        $two->delete(); $two->restore();
        check([2,2], [Plot::query()->count(),Plant::query()->where('plot_id', '<', 3)->count()]);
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
    'listeners'=>static function (): void {
        $basket = Basket::query()->create(['name'=>'b']);
        check($basket->id, Egg::query()->sole()->basket_id);
        (new Door)->forceFill(['label'=>'old','locked'=>1])->save();
        Knob::query()->create(['name'=>'k']);
        Stone::query()->create(['name'=>'s'])->forceDelete();
        $pa = Pa::query()->create(['name'=>'p']);
        foreach ([1,0,0] as $keep) $pa->kids()->create(['keep'=>$keep]);
        $pa->delete();
        Rock::query()->create(['name'=>'r'])->delete();
        $near = Near::query()->create(['name'=>'n']);
        $near->delete();
        $near->restore();
        Slugged::query()->create(['slug'=>'s']);
        Coin::query()->create(['name'=>'c']);
        $leaf = Leaf::query()->create(['hits'=>1]);
        $leaf->remove();
        check(0, Leaf::query()->count());
    },
    'mutators'=>static function (): void {
        ProbeOrder::query()->create(['code'=>'x-9']);
        ProbeCached::query()->create(['name'=>'Ana']);
        ProbeNewAttribute::query()->create(['name'=>'  hi ']);
        ProbeCastWrite::query()->create(['size'=>Listing::factory()->create()->id]);
        ProbeCastCreate::query()->create(['name'=>'cast']);
        Ticket::factory()->create(['slug'=>'my-slug']);
        // strtoupper() leaves alone what is not ASCII.
        ProbeOrder::query()->create(['code'=>'ñandú-é']);
        foreach (['x<!-- a > b -->y',"<!-- don't --> text",'a<b <c> d>e','x<!-->y-->z','ends<','x<(a>b)>y','<a title="1>2">link</a>','1 < 2','open <b'] as $name) Stripped::query()->create(['name'=>$name]);
    },
    'values'=>static function (): void {
        ProbeFlat::factory()->create();
        ProbeUniqid::factory()->create();
        ProbeNumber::factory()->create();
        ProbeNumerify::factory()->create();
        ProbeNull::query()->create(['name'=>'null']);
        foreach (['','ñandú',str_repeat('a', 55),str_repeat('b', 64),str_repeat('c', 200)] as $name) ProbeHash::query()->create(['name'=>$name]);
        ProbeRound::query()->create(['rate'=>1.4999999999]);
        Rooted::query()->forceCreate(['name'=>'rooted']);
    },
    'conditions'=>static function (): void {
        foreach ([['a',null],['b',null],['b','c']] as [$name,$label]) ProbeScopes::query()->create(['name'=>$name,'label'=>$label,'size'=>1,'total'=>0,'active'=>true]);
        $last = ProbeScopes::query()->create(['name'=>'z','size'=>2,'total'=>-1,'active'=>false]);
        $mine = static fn()=>ProbeScopes::query()->where('id', '>', $last->id - 4);
        check([4,1,4], [$mine()->flagged(null)->count(),$mine()->flagged(false)->count(),$mine()->flagged(true)->count()]);
        check([3,1,4], [$mine()->picky(true, true)->count(),$mine()->picky(true, false)->count(),$mine()->picky(false, true)->count()]);
        check([4,4,3], [$mine()->over(null)->count(),$mine()->over(0.0)->count(),$mine()->over(-0.5)->count()]);
        check(2, ProbeScopes::query()->mix()->count());
        check([2,0,4], [$mine()->top(2)->get()->count(),$mine()->top(0)->get()->count(),$mine()->top(-1)->get()->count()]);
        check([3,4], [$mine()->few()->get()->count(),$mine()->sized()->count()]);
        foreach ([['a','b'],['a','c'],['d','c']] as [$event,$about]) Trail::query()->create(['event'=>$event,'about'=>$about,'order_id'=>$last->id]);
        check(1, $last->logs()->count());
        Order::factory()->create(['code'=>'T-1'])->delete();
        Order::factory()->create(['code'=>'T-2']);
        ProbeTrashed::query()->create(['name'=>'trashed']);
    },
    'rewrites'=>static function (): void {
        foreach ([NullGiver::class,ShoutConstant::class,HalvedGiver::class] as $giver) $giver::query()->create([]);
        NullCasted::factory()->create();
        Binned::query()->create(['name'=>'gone'])->delete();
        Binned::query()->create(['name'=>'kept']);
        BinnedAsker::query()->create([]);
        Coded::factory()->create();
        EmptyId::query()->create(['uid'=>'']);
        TwiceMutated::query()->create(['name'=>'A B']);
        UniqueShape::factory()->create();
        Preset::factory()->create();
        $back = Returned::query()->create([]);
        $back->delete();
        $back->restore();
        LoadEnds::query()->create([])->delete();
        UnsetEnds::query()->create([])->delete();
    },
    'deleted rows'=>static function (): void {
        $new = static fn()=>Undead::query()->create(['size'=>1]);
        $new()->delete();
        $new()->close();
        Undead::query()->create(['name'=>'again']);
        $new()->again();
        $new()->tell($new());
        $new()->tell(null);
        foreach ([null,2,3] as $n) $new()->number($n);
        $new()->grown();
        Undead::query()->create(['name'=>'grows']);
        $new()->grown();
        $order = Order::factory()->create();
        Order::factory()->create(['parent_id'=>$order->id])->delete();
        $order->countChildren();
        foreach ([true,false] as $ends) { $new()->choose($ends); $new()->leave($ends); }
    },
    'changed values'=>static function (): void {
        $row = Tally::query()->create(['name'=>'tally','size'=>1]);
        $row->plus(1); $row->next(1); $row->maybe(null); $row->maybe(1); $row->orElse(null); $row->orElse(1);
        $row->gives(1); $row->catches(4, 7); $row->catches(4, null); $row->twice();
        foreach ([true,false] as $does) { $row->inIf(1, $does); $row->setIf(1, $does); $row->local($does); $row->word('w', $does); }
        $row->named();
        $say = static fn(int $n)=>Tally::query()->create(['name'=>'says','size'=>$n]);
        $say($row->sum(1)); $say($row->asks(1)); $say($row->asksCaught(4)); $say($row->swap(1, 2));
        foreach ([true,false] as $does) { $say($row->sumIf(1, $does)); $say($row->localIf($does)); $say($row->sumMaybe(1, $does)); Tally::query()->create(['name'=>$row->wordIf('w', $does)]); }
        $say($row->less(null, 1)); $say($row->less(5, null)); $say($row->less(5, 3));
        Undead::query()->create(['name'=>'tale']); $row->defaults(); $row->rowGiven(); $row->fills(null, true); $row->fills(null, false); $row->fills(1, false);
        foreach ([Tally::capped(7),Tally::capped(2),Tally::five(),Tally::five(2),Tally::more(3),Tally::more(null),Tally::deep(7),Tally::deep(null),Tally::using(3),Tally::using(1),Tally::early(4),Tally::early(null),Tally::refs(3),Tally::refs(1),Tally::numeric(2),Tally::numeric(null),Tally::tested(1),Tally::tested(2),Tally::retold(1),Tally::retold(2),Tally::search('in'),Tally::search(null)] as $found) $say($found->count());
        foreach ([true,false] as $does) $row->tiers(Tier::Free, Tier::Paid, $does);
        $gone = Binned::query()->create(['name'=>'gone']); $gone->delete();
        $row->among($gone->id); $row->among(0);
        Knob::query()->create(['name'=>'more']); $row->turns(50, 4);
        // The states of a factory that comes after the one that asks for them, and one after another.
        AOwner::factory()->create(); AOwner::factory()->by()->create();
        ZPet::factory()->loud()->create(); ZPet::factory()->renamed()->create(); ZPet::factory()->twin()->create();
        ZPet::factory()->counted(3)->create(); ZPet::factory()->apart(3)->create(); ZPet::factory()->named('Rex')->create();
        ZPet::factory()->given()->create(); ZPet::factory()->given()->loud()->create(); ZPet::factory()->loud()->create();
        ZPet::factory()->telling(ZPet::factory()->create())->create();
        ABag::factory()->packed()->create(); ZPet::factory()->longer()->longer()->create(); ZPet::factory()->busy()->plain()->create(); ZPet::factory()->naming(ZPet::factory()->create())->create();
        ZPet::factory()->count(2)->counting(ZPet::factory()->create())->create();
        $leader = ZPet::factory()->create(); ZPet::factory()->counting($leader)->following($leader)->create(); ZPet::factory()->counting($leader)->perhaps($leader)->create(); ZPet::factory()->perhaps()->create(); ZPet::factory()->led(ZPet::factory()->create())->create();
        ATag::factory()->slipped()->create(); ABadge::factory()->slipped()->create(); AUnit::factory()->slipped()->create(); AChild::factory()->slipped()->create(); AMarked::factory()->yen()->create();
        AEarly::factory()->create(); AEarly::factory()->both()->yen()->create(); APriced::factory()->create(); APriced::factory()->priced()->create(); ATwice::factory()->near()->create();
        ASeam::factory()->both()->create(); ASeam::factory()->both()->dinar()->beside()->create(); ZPet::factory()->trimmed()->create(); ZPet::factory()->sewing()->create(); ABlank::factory()->create(); ALooked::factory()->create(); ATied::factory()->create(); AGuest::factory()->by(ZPet::factory()->create())->create(); AGuest::factory()->by(ZPet::factory()->create())->firstly()->create(); AGuest::factory()->both(ZPet::factory()->create())->create(); AGuest::factory()->called(ZPet::factory()->create())->create(); foreach (['by', 'late', 'plainly'] as $state) AHost::factory()->$state(ZPet::factory()->create(['label'=>"of $state"]))->create(); AHost::factory()->plainly(ZPet::factory()->create())->seconded()->create(); AHost::factory()->moved(ZPet::factory()->create(['label'=>'one']), ZPet::factory()->create(['label'=>'two']))->create(); ALodger::factory()->create(); ALodger::factory()->by(ARenamed::factory()->create(['refresh'=>'far']))->create(); APaired::factory()->by(ZPet::factory()->create())->create(); APaired::factory()->both(ZPet::factory()->create(), ZPet::factory()->create())->create(); AHost::factory()->owned()->create(); AHost::factory()->kept()->create(); AHost::factory()->worded(ZPet::factory()->create(['label'=>'of worded']))->create(); AShout::factory()->create(); AShout::factory()->echoed()->create(); ATagged::factory()->create(); AKin::factory()->create(); AHeed::factory()->create(); ADue::factory()->create(); ADue::factory()->kinded()->create(); APair::factory()->create(); APair::factory()->labelled()->create(); APair::factory()->both()->born()->create(); ABorn::factory()->create(); ABorn::factory()->kinded()->create();
        // The object doesn't know what a query writes.
        $kept = ZPet::factory()->create(['label'=>'old']); ZPet::query()->where('id', $kept->id)->update(['label'=>'new']); ZPet::factory()->following($kept)->create(); ASum::factory()->create(); ASum::factory()->dear()->named()->create();
        ZPet::factory()->leading($leader)->following($leader)->create();
    },
    'chosen'=>static function (): void {
        // Nothing but the row says that it is on another connection.
        Basket::query()->create(['name'=>'here']);
        $basket = Basket::on('tenant')->create(['name'=>'there']);
        check([1,1], [$basket->eggs()->count(),DB::connection('tenant')->table('eggs')->count()]);
        Near::query()->create(['name'=>'here']);
        $near = Near::on('tenant')->create(['name'=>'there']);
        $near->delete();
        check([1,0], [Near::query()->where('name', 'here')->count(),Near::on('tenant')->count()]);
        $near->restore();
        check(1, Near::on('tenant')->count());
    },
    'key refused'=>static function (): void {
        // Eloquent would change every seat, and Rust refuses: neither does it here.
    },
    'texts'=>static function (): void {
        foreach ([['short','INV-12abc',null],[str_repeat('b', 60),'INV- 7',3],['xéyz','INV-2.1',-4],['ab','INV-1e3x',123456],['abc','INV-.5',0],['abc','INV-99999999999999999999',null],['abc','',null]] as [$name,$copy,$size]) TextCut::query()->create(['name'=>$name,'copy'=>$copy,'size'=>$size]);
        foreach (['','0',null,'there'] as $label) EmptyLabel::query()->create(['label'=>$label]);
        Configured::factory()->create();
        Shaped::query()->create(['state'=>Tier::Paid,'label'=>'some']);
        Shaped::query()->create([]);
    },
    'dates'=>static function (): void {
        $one = Dated::query()->create(['name'=>'one','due_on'=>'2026-02-01 15:20:00','seen_on'=>'2026-02-01 15:20:00','published_at'=>'2026-01-02 00:00:00','created_at'=>'2026-01-01 00:00:00']);
        $two = Dated::query()->create(['name'=>'two','published_at'=>'2026-01-01 00:00:00','created_at'=>'2026-01-02 00:00:00']);
        check('one', Dated::query()->newest()->first()->name);
        $one->copyDay();
        $two->ends();
    },
    'clocks'=>static function (): void {
        // The hour that Madrid has twice, the one that it has not, and any other.
        foreach (['2026-10-25 02:30:00','2026-03-29 02:30:00','2026-07-01 12:00:00'] as $text) Clocked::query()->create(['name'=>'clock','text'=>$text]);
        $before = Ticking::query()->create(['name'=>'before','starts_at'=>now()->subHour()]);
        Ticking::factory()->tagged()->create(['name'=>'after','starts_at'=>now()->addHour()]);
        check(1, Ticking::query()->late()->count());
        $before->turn(); $before->see();
    },
    'chores'=>static function (): void {
        Pairing::query()->create(['name'=>'pair']);
        $new = static fn(string $name, ?string $code = null)=>Chore::query()->create(['name'=>$name,'code'=>$code,'copy'=>'chore']);
        $new('a'); $new('c', 'a'); $last = $new('c');
        $last->turns();
        $new('gone')->delete(); $new('here');
        $last->purge();
        check(3, Chore::withTrashed()->where('copy', 'chore')->count());
        $new('late')->delete(); $new('late');
        $last->purgeTrashed();
        check(4, Chore::withTrashed()->where('copy', 'chore')->count());
        $new('held'); $last->forget(); $last->hold();
        $basket = Basket::query()->create(['name'=>'shelter']);
        check([true,false], [Sheltered::query()->create(['basket_id'=>$basket->id,'note'=>'in'])->real(),Sheltered::query()->create(['basket_id'=>0,'note'=>'out'])->real()]);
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
