<?php
declare(strict_types=1);

namespace Tests;

use App\Models\{Order, Tenant, User};
use Illuminate\Http\Request;
use Illuminate\Support\Facades\{DB, Http, Route, Schema};

// An invented shop: a portal on a host of its own, and one host for each tenant.
abstract class TestCase extends \Illuminate\Foundation\Testing\TestCase
{
    protected const WAIT = 'Order sent';

    public function createApplication()
    {
        $app = \Illuminate\Foundation\Application::configure(dirname(__DIR__))->withExceptions()->withMiddleware()->create();
        $app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
        // A function of Pest.php, before the test case is ready.
        config(['shop.fee'=>priceWithCurrency(0)]);
        config(['app.key'=>'base64:'.base64_encode(str_repeat('k',32)),'session.driver'=>'array','cache.default'=>'array','shop.domain'=>'portal.localhost',
            'database.default'=>'memory','database.connections.memory'=>['driver'=>'sqlite','database'=>':memory:']]);
        $page = static fn(string $body): string=>'<!doctype html><link rel="icon" href="data:,">'.$body;
        Route::middleware('web')->group(static function () use ($page): void {
            $orders = static fn(?Tenant $tenant): string=>Order::query()->where('tenant_id',$tenant?->id)->get()
                ->map(static fn($order)=>"<li id=\"row-$order->id\">".e($order->name).'</li>')->implode('');
            Route::domain('{shop}.portal.localhost')->group(static function () use ($page,$orders): void {
                $tenant = static fn(string $shop): Tenant=>Tenant::query()->where('slug',$shop)->firstOrFail();
                Route::get('/',static fn(string $shop)=>$page('<h1>Shop '.e($tenant($shop)->name).'</h1><ul>'.$orders($tenant($shop)).'</ul><a href="'.route('shop.about',['shop'=>$shop]).'">About</a>'));
                Route::get('/about',static fn(string $shop)=>$page('<h1>About '.e($tenant($shop)->name).'</h1>'))->name('shop.about');
                Route::get('/orders/{order}',static fn(string $shop,int $order)=>$page('<h1>'.e($tenant($shop)->name).': '.
                    e(Order::query()->where('tenant_id',$tenant($shop)->id)->findOrFail($order)->name).'</h1>'));
            });
            Route::get('/',static fn()=>$page('<h1>Portal</h1><p id="host">'.request()->getHost().'</p><a href="/login">Sign in</a>'));
            Route::get('/login',static fn()=>$page('<form method="post">'.csrf_field().'<input name="email"><button>Enter</button></form>'.session('refused')))->name('login');
            Route::post('/login',static function (Request $request) {
                $user = User::query()->where('email',$request->input('email'))->first();
                if (!$user) return redirect('/login')->with('refused','<p>Nobody has that address</p>');
                session(['user'=>$user->id]);
                return redirect('/account');
            });
            Route::get('/account',static function () use ($page) {
                $user = User::query()->find(session('user'));
                return $page($user ? '<h1>Hello '.e($user->email).'</h1><p id="role">'.e($user->role).'</p>' : '<h1>Nobody</h1>');
            });
            // The process of the test keeps its session from one page to the next. The browser keeps the cookie.
            Route::get('/visits',static fn()=>$page('<p>'.(request()->hasCookie(config('session.cookie')) ? 'Known browser' : 'New browser').'</p>'));
            Route::get('/first',static fn()=>$page('<h1>First</h1>'));
            Route::get('/second',static fn()=>$page('<h1>Second</h1>'));
            Route::get('/orders',static fn()=>$page('<h1>Orders</h1><ul>'.$orders(null).'</ul><p id="total">'.Order::query()->count().'</p>'));
            Route::get('/orders/{order}',static fn(int $order)=>$page('<h1>'.e(Order::query()->findOrFail($order)->name).'</h1>'));
            Route::get('/wizard/{step}',static fn(int $step)=>$page("<h1>Step $step</h1><form method=\"post\" action=\"/wizard/$step\">".csrf_field().
                '<input name="value"><button>Next</button></form><button id="help" onclick="this.insertAdjacentHTML(\'afterend\',\'<p id=note>Ask us</p>\')">Help</button>'));
            Route::post('/wizard/{step}',static function (Request $request,int $step) use ($page) {
                if ($step<3) return redirect('/wizard/'.($step+1));
                Order::query()->create(['name'=>$request->input('value') ?: 'Unnamed']);
                return redirect('/sent');
            });
            Route::get('/bound',static function () use ($page) {
                event('shop.seen',['bound']);
                return $page('<h1>'.e(app()->bound('shop.title') ? app('shop.title') : 'No title').'</h1>');
            });
            Route::get('/price',static fn()=>$page('<p id="price">'.e(Http::get('http://prices.invalid/price')->body()).'</p>'));
            Route::get('/sent',static fn()=>$page('<h1>Order sent</h1><p id="name">'.e(Order::query()->latest('id')->value('name')).'</p>'));
        });
        Route::getRoutes()->refreshNameLookups();
        return $app;
    }

    protected function setUp(): void
    {
        parent::setUp();
        Schema::create('users',static function ($table) { $table->id(); $table->string('email'); $table->string('role')->default('member'); });
        Schema::create('tenants',static function ($table) { $table->id(); $table->string('slug'); $table->string('name'); });
        Schema::create('orders',static function ($table) { $table->id(); $table->string('name'); $table->unsignedBigInteger('tenant_id')->nullable(); });
        DB::beginTransaction();
    }

    protected function tearDown(): void
    {
        DB::rollBack();
        parent::tearDown();
    }

    protected function order(string $name, ?Tenant $tenant = null): Order
    {
        return Order::query()->create(['name'=>$name,'tenant_id'=>$tenant?->id]);
    }

    protected function assertOrders(int $count): void
    {
        $this->assertSame($count,Order::query()->count());
    }

    // Overridden by the test case of the browser tests.
    protected function title(): string
    {
        return 'Nothing';
    }

    protected function seesTitle(object $page): object
    {
        return $page->assertSee($this->title());
    }

    protected function noteOrders(int $count): void
    {
        $this->assertSame($count,Order::query()->count());
    }
}
