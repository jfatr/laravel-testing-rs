<?php
declare(strict_types=1);

use Illuminate\Http\Request;
use Illuminate\Support\Facades\{DB,Route,Schema};

// The application of verify-browser-roles.sh with a server for each case: its users are in the open
// transaction of the test, and its sessions in the memory of the process.
abstract class ServedCase extends Illuminate\Foundation\Testing\TestCase
{
    public function createApplication()
    {
        $app=Illuminate\Foundation\Application::configure(getenv('ROLES_APP'))->withExceptions()->withMiddleware()->create();
        $app->make(Illuminate\Contracts\Console\Kernel::class)->bootstrap();
        config(['app.key'=>'base64:'.base64_encode(str_repeat('k',32)),'session.driver'=>'array','cache.default'=>'array',
            'database.default'=>'memory','database.connections.memory'=>['driver'=>'sqlite','database'=>':memory:']]);
        $page=static fn(string $body)=>'<!doctype html><link rel="icon" href="data:,">'.$body;
        Route::middleware('web')->group(static function () use ($page) {
            Route::get('/open',static fn()=>$page('<p>Open page</p>'));
            Route::get('/login',static fn()=>$page('<form method="post">'.csrf_field().'<input id="email" name="email"><button>Sign in</button></form>'.session('refused')))->name('login');
            Route::post('/login',static function (Request $request) {
                $user=DB::table('users')->where('email',$request->input('email'))->first();
                if (!$user) return redirect('/login')->with('refused','<p role="alert">Nobody has that address</p>');
                session()->regenerate();
                session(['user'=>$user->id]);
                return redirect('/panel');
            });
            Route::get('/panel',static function () use ($page) {
                $user=DB::table('users')->find(session('user'));
                return $user ? $page('<h1>Hello '.e($user->email).'</h1><p id="role">'.e($user->role).'</p><ul>'.
                    DB::table('notes')->get()->map(static fn($note)=>"<li id=\"row-$note->id\">".e($note->text)." <button onclick=\"this.replaceWith('Read')\">Open</button></li>")->implode('').'</ul>') : redirect('/login');
            });
        });
        return $app;
    }

    protected function setUp(): void
    {
        parent::setUp();
        Schema::create('users',static function ($table) { $table->id(); $table->string('email'); $table->string('role'); });
        Schema::create('notes',static function ($table) { $table->id(); $table->string('text'); });
        DB::beginTransaction();
    }

    protected function tearDown(): void
    {
        DB::rollBack();
        parent::tearDown();
    }

    // LARAVEL_TEST_ROLE_MODELS=before: the user of a role, before the browser signs in.
    public function browserRoleModel(string $helper, ?string $email, array $modules): object
    {
        $role=strtolower(substr($helper,strlen('browsingAs')));
        $email??="$role@example.test";
        if ($email!=='nobody@example.test') DB::table('users')->insert(['email'=>$email,'role'=>$role]);
        return (object)['email'=>$email,'role'=>$role];
    }
}
