#!/usr/bin/env bash
# Tests that call the packages of the application: Livewire components, Inertia pages and Laravel's own
# checks of a response, each with cases that must fail.
set -euo pipefail
cd "$(dirname "$0")/.."
# Action predicates are not Mockery expectations. Preserve a false result too.
php <<'PHP'
<?php
namespace Filament\Actions;
$octaneStream = $reuseSession = true;
require 'migration/unit/adapter.php';
class Action {
    public function shouldOverlayParentActions(): bool { return false; }
    public function shouldReturnText(): string { return 'no'; }
}
$action = new Action();
if (\PestRustUnit\applicationPredicate($action,'shouldOverlayParentActions')()!==false) exit(1);
try {
    \PestRustUnit\applicationPredicate($action,'shouldReturnText');
    exit(1);
} catch (\Error $error) {
    if ($error->getMessage()!=='Expected an application predicate') throw $error;
}
PHP
autoload=$(realpath "${1:?Supply Composer autoload with Laravel, Livewire, Inertia, Mockery and PHPUnit}")
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cp migration/unit/adapter.php "$dest/adapter.php"
php -r '
require $argv[1];
$octaneStream = $reuseSession = true;
require $argv[2];
$make = \PestRustUnit\expression("(fn() => [\1, \1])",true);
foreach ([[7,8],[9,10]] as $values) {
    $job = new \Laravel\SerializableClosure\SerializableClosure($make($values));
    if (unserialize(serialize($job))()!==$values) exit(1);
}
' "$autoload" "$dest/adapter.php"
mkdir -p "$dest"/{app,billing,bootstrap/cache,config,resources/views/components,routes,storage/{logs,framework/{views,sessions,cache}},tests}
ln -s "$(dirname "$autoload")" "$dest/vendor"
echo '{"autoload":{"psr-4":{"App\\":"app/","Billing\\":"billing/"}}}' > "$dest/composer.json"
cat > "$dest/app/Counter.php" <<'PHP'
<?php
namespace App;
class Counter extends \Livewire\Component {
    public int $count = 0;
    public string $name = '';
    protected $listeners = ['refresh'=>'again'];
    public function again(): void { $this->dispatch('refreshed'); }
    public function add(int $by): void { $this->count += $by; $this->dispatch('added',by: $by); }
    public function save(): void { $this->validate(['name'=>'required']); }
    public function render(): string { return '<div>Total {{ $count }}</div>'; }
}
PHP
echo '<div>@inertia</div>' > "$dest/resources/views/app.blade.php"
cat > "$dest/boot.php" <<PHP
<?php
require '$autoload';
spl_autoload_register(fn(\$class) => is_file(\$file='$dest/app/'.basename(strtr(\$class,'\\\\','/')).'.php') && \$class==='App\\\\'.basename(\$file,'.php') && require \$file);
spl_autoload_register(fn(\$class) => \$class==='Billing\\Box' && require '$dest/billing/Box.php');
final class ExampleCase extends \Illuminate\Foundation\Testing\TestCase {
    public function createApplication() {
        \$app = \Illuminate\Foundation\Application::configure('$dest')->withExceptions()->withMiddleware()->create();
        \$app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
        config(['app.key'=>'base64:'.base64_encode(str_repeat('k',32)),'session.driver'=>'array','cache.default'=>'array','inertia.testing.ensure_pages_exist'=>false,'inertia.pages.ensure_pages_exist'=>false]);
        \Illuminate\Support\Facades\Route::middleware('web')->group(function () {
            \Illuminate\Support\Facades\Route::post('/names',fn() => request()->validate(['name'=>'required','age'=>'integer']));
            \Illuminate\Support\Facades\Route::get('/flash',fn() => redirect('/names')->with('status','saved'));
            \Illuminate\Support\Facades\Route::get('/page',fn() => \Inertia\Inertia::render('Users/Index',['users'=>[['name'=>'Ana'],['name'=>'Luis']],'total'=>2]));
        });
        return \$app;
    }
    public function scenario(): void {}
    public function open(): static { \$this->setUp(); \$this->withoutMiddleware(\Illuminate\Foundation\Http\Middleware\PreventRequestForgery::class); return \$this; }
}
// PHPUnit reads its configuration to write what failed. The suite builds it from phpunit.xml.
(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
return (new ExampleCase('scenario'))->open();
PHP
export UNIT_BOOTSTRAP="$dest/boot.php" APP_ENV=testing TELESCOPE_ENABLED=false DB_CONNECTION=sqlite DB_DATABASE=:memory:
translate() {
    php migration/unit.php "$dest/tests/$1Test.php" "$dest/$1" || { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
# All of the first file pass, and each case of the second fails for the reason it gives.
cat > "$dest/tests/GoodTest.php" <<'PHP'
<?php
use App\Counter;
use Inertia\Testing\AssertableInertia as Assert;
use Livewire\Features\SupportTesting\Testable;
use Livewire\Livewire;
use function Pest\Livewire\livewire;
use function Pest\Laravel\post;

mutates(Counter::class);

function counted(Testable $component, int $by): Testable { return $component->call('add',$by); }
function untyped($component) { return $component->call('save'); }

test('component',function () {
    $counter = Livewire::test(Counter::class,['count'=>2]);
    $counter->assertSet('count',2)->call('add',3)->assertSet('count',5)->assertSee('Total 5')->assertDontSee('Total 2')->assertDispatched('added',by: 3);
    expect($counter->get('count'))->toBe(5);
    expect($counter->instance())->toBeInstanceOf(Counter::class);
});
test('component of a helper',function () {
    counted(livewire(Counter::class),4)->assertSet('count',fn (int $count): bool => $count === 4)->assertOk()->assertNotDispatched('removed');
    untyped(Livewire::test(Counter::class))->assertOk()->assertHasErrors(['name'=>'required']);
});
test('session',function () {
    $this->post('/names',['age'=>'x'])->assertSessionHasErrors(['name','age'])->assertInvalid('name');
    post('/names',['name'=>'Ana'])->assertSessionHasNoErrors()->assertSessionDoesntHaveErrors('name');
    $this->get('/flash')->assertRedirect('/names')->assertSessionHas('status','saved')->assertSessionMissing('error');
});
test('page',function () {
    $this->get('/page')->assertInertia(fn (Assert $page) => $page->component('Users/Index')
        ->has('users',2,fn (Assert $user) => $user->where('name','Ana'))->where('total',2)->missing('secret'));
});
PHP
translate Good
"$dest/Good/run" --test-threads=2
cat > "$dest/tests/BadTest.php" <<'PHP'
<?php
use App\Counter;
use Inertia\Testing\AssertableInertia as Assert;
use Livewire\Livewire;

function untyped($component) { return $component->call('add',1); }

test('state',function () { Livewire::test(Counter::class)->call('add',3)->assertSet('count',4); });
test('text',function () { Livewire::test(Counter::class)->assertSee('Total 9'); });
test('event',function () { Livewire::test(Counter::class)->call('add',3)->assertNotDispatched('added'); });
test('errors',function () { untyped(Livewire::test(Counter::class))->assertHasErrors('name'); });
test('status',function () { Livewire::test(Counter::class)->assertForbidden(); });
test('session',function () { $this->post('/names',['name'=>'Ana'])->assertSessionHasErrors('name'); });
test('flash',function () { $this->get('/flash')->assertSessionHas('status','deleted'); });
test('valid',function () { $this->post('/names',[])->assertSessionDoesntHaveErrors('name'); });
test('page name',function () { $this->get('/page')->assertInertia(fn (Assert $page) => $page->component('Users/Show')); });
test('page prop',function () { $this->get('/page')->assertInertia(fn (Assert $page) => $page->has('users',2,fn (Assert $user) => $user->where('name','Eva'))); });
test('page left',function () { $this->get('/page')->assertInertia(fn (Assert $page) => $page->has('users.0',fn (Assert $user) => $user->missing('name'))); });
PHP
translate Bad
if "$dest/Bad/run" --test-threads=2 2>&1 | cat > "$dest/log"; then cat "$dest/log"; exit 1; fi
grep -q '0 passed; 11 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
# They fail in the check and not for another reason, such as a component taken for a response.
if grep -E 'TypeError|ServiceException|must be of type|BadMethodCallException|Expected a Laravel' "$dest/log"; then exit 1; fi
# What each one says is what PHPUnit says in Pest.
for text in 'matches expected 4' 'Total 0</div>' 'event [added] was not fired' 'Component has no errors' 'status code [403]' \
    'missing expected key [errors]' 'Unexpected Inertia page component' 'unexpected error: name' '[users.0.name] does not match'; do grep -qiF "$text" "$dest/log" || { echo "missing: $text"; cat "$dest/log"; exit 1; }; done

# What the tests of packages lean on: their facades as a mock, $this->fail() in a callback of the application, an
# event for a component, the files of the application that a test reads, and rows that are declared elsewhere.
mkdir -p "$dest"/{tests/Datasets,database/migrations}
cat > "$dest/billing/Rows.php" <<'PHP'
<?php
namespace Billing;
trait Rows {
    public function append(string $key, array &$rows): void { $rows[] = $key; }
}
PHP
cat > "$dest/billing/Box.php" <<'PHP'
<?php
namespace Billing;
require_once __DIR__.'/Rows.php';
class Box {
    use Rows;
    private array $items = [];
    public function put(string $key,mixed $value): static { $this->items[$key] = $value; return $this; }
    public function get(string $key): mixed { return $this->items[$key]; }
    public function fill(array &$rows): int { $rows[] = 'x'; return 2; }
    public function each(string $first,string &...$rest): int { return count($rest); }
}
PHP
echo '<?php namespace App; class Svc { private string $secret = "s"; public function fill(array &$rows): int { $rows[] = 1; return 1; } }' > "$dest/app/Svc.php"
echo '<?php namespace App; class Child extends \Billing\Box { }' > "$dest/app/Child.php"
echo '<?php namespace App; class Clock { public function now(): string { return "noon"; } }' > "$dest/app/Clock.php"
echo '<?php namespace App; class Time extends \Illuminate\Support\Facades\Facade { protected static function getFacadeAccessor() { return Clock::class; } }' > "$dest/app/Time.php"
echo '<?php namespace App; class OldTime extends Time {}' > "$dest/app/OldTime.php"
echo "<?php return ['limit'=>3];" > "$dest/config/limits.php"
cat > "$dest/database/migrations/2026_01_01_000000_create_notes.php" <<'PHP'
<?php
return new class extends \Illuminate\Database\Migrations\Migration {
    public function up(): void { cache(['notes'=>'up']); }
    public function down(): void { cache(['notes'=>'down']); }
};
PHP
cat > "$dest/tests/Datasets/Names.php" <<'PHP'
<?php
use App\Clock;
dataset('names',['ana'=>['Ana',Clock::class],'luis'=>['Luis',Clock::class]]);
PHP
echo "<?php dataset('names',['far'=>['Far','Nobody']]);" > "$dest/Datasets.php"
cat > "$dest/tests/MoreTest.php" <<'PHP'
<?php
use App\Counter;
use App\OldTime;
use App\Time;
use Livewire\Livewire;
use PHPUnit\Framework\AssertionFailedError;

const ROUTES = ['first'=>['a',1],'second'=>['b',2]];
function validateName(string $name, Closure $fail): void { if ($name==='') $fail('empty name'); }

test('facade',function () {
    auth()->shouldUse('web');
    Time::shouldReceive('now')->once()->andReturn('midnight');
    OldTime::shouldReceive('zone')->with('x')->andReturn(redirect('/zone'));
    expect(Time::now())->toBe('midnight')->and(OldTime::zone('x')->getTargetUrl())->toEndWith('/zone');
});
test('callback that is not called',function () {
    validateName('Ana',fn (string $message) => $this->fail($message));
    expect(true)->toBeTrue();
});
test('callback that fails',function () { validateName('',fn (string $message) => $this->fail($message)); })->fails('empty name');
test('failure as an exception',function () { validateName('',fn (string $message) => $this->fail($message)); })->throws(AssertionFailedError::class);
test('event',function () { Livewire::test(Counter::class)->dispatch('refresh')->assertDispatched('refreshed'); })->skipOnWindows();
test('files',function () {
    expect((require base_path('config/limits.php'))['limit'])->toBe(3);
    $migration = include database_path('migrations/2026_01_01_000000_create_notes.php');
    $migration->up();
    expect(cache('notes'))->toBe('up');
});
test('object of its own namespace',function () { $box = new Billing\Box; $key = 'a'; $rows = [1]; expect($box->put($key,$rows)->get($key))->toBe([1]); });
test('mocks beside its own namespace',function () {
    $rows = []; $one = 1;
    $mock = Mockery::mock(App\Svc::class); $mock->shouldReceive('fill')->once()->andReturn(9);
    $partial = Mockery::mock(Billing\Box::class)->makePartial(); $partial->shouldReceive('fill')->once()->andReturn(8);
    $spy = Mockery::spy(App\Svc::class); $spy->fill($rows);
    expect([$mock->fill($rows),$partial->fill($rows),$partial->put('a',$one)->get('a')])->toBe([9,8,1]);
});
test('result of an inherited method',function () { $child = new App\Child; $rows = [1]; if ($rows) { $child->fill($rows); } expect($child->fill($rows))->toBe(2); });
test('closure of a private property',function () { $suffix = '!'; expect((fn ($end) => $this->secret.$end)->call(new App\Svc,$suffix))->toBe('s!'); });
test('callables that take values',function () { $box = new Billing\Box; $key = 'a'; $put = $box->put(...); $put($key,$key); expect($box?->get($key))->toBe('a'); });
test('cookie',function () { expect(cookie('theme','dark')->getValue())->toBe('dark'); });
test('rows of a folder',function (string $name,string $class) { expect($name)->toBeIn(['Ana','Luis'])->and($class)->toBe('App\Clock'); })->with('names');
test('rows of a constant',function (string $name,int $number) { expect(ROUTES['second'])->toBe([$name,$number]); })->with(['b'=>ROUTES['second']]);
test('rows of a provider',function (array $draft,string $title) { expect($draft['title'])->toBe($title); })->with(function (): array {
    $draft = ['title'=>'x','tags'=>['a']];
    return ['same'=>[$draft,'x'],'other'=>[[...$draft,'title'=>'y'],'y']];
});
test('snapshot',function (string $name) {
    expect("Hello $name")->toMatchSnapshot();
    expect(['name'=>$name])->toMatchSnapshot();
})->with(['Ana','Eva_1']);
test('same file name',function (string $mark) { expect("Hello$mark")->toMatchSnapshot(); })->with(['!','?']);
PHP
mkdir -p "$dest/tests/.pest/snapshots/MoreTest" "$dest/tests/.pest/snapshots/LessTest"
for name in Ana Eva__1; do
    printf 'Hello %s' "${name/__/_}" > "$dest/tests/.pest/snapshots/MoreTest/snapshot_with_data_set____${name}___.snap"
    printf '{\n    "name": "%s"\n}' "${name/__/_}" > "$dest/tests/.pest/snapshots/MoreTest/snapshot_with_data_set____${name}_____2.snap"
done
echo -n 'Hello!' > "$dest/tests/.pest/snapshots/MoreTest/same_file_name_with_data_set________.snap"
echo -n 'Hello?' > "$dest/tests/.pest/snapshots/MoreTest/same_file_name_with_data_set__________2.snap"
echo -n 'Hello Luis' > "$dest/tests/.pest/snapshots/LessTest/another_text.snap"
translate More
"$dest/More/run" --test-threads=2 2>&1 | cat > "$dest/log" || { cat "$dest/log"; exit 1; }
grep -q '21 passed; 0 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
cat > "$dest/tests/LessTest.php" <<'PHP'
<?php
use App\Counter;
use App\Time;
use Livewire\Livewire;

const ROUTES = ['first'=>['a',1],'second'=>['b',2]];
function validateName(string $name, Closure $fail): void { if ($name==='') $fail('empty name'); }

test('facade not called',function () { Time::shouldReceive('now')->once()->andReturn('midnight'); expect(app()->bound('nothing'))->toBeFalse(); });
test('facade with another argument',function () { Time::shouldReceive('zone')->with('x')->andReturn(1); expect(Time::zone('y'))->toBe(1); });
test('callback that fails',function () { validateName('',fn (string $message) => $this->fail($message)); expect(true)->toBeTrue(); });
test('failure that does not come',function () { validateName('Ana',fn (string $message) => $this->fail($message)); })->fails('empty name');
test('another failure',function () { validateName('',fn (string $message) => $this->fail($message)); })->fails('short name');
test('event',function () { Livewire::test(Counter::class)->dispatch('refresh')->assertNotDispatched('refreshed'); });
test('files',function () { expect((require base_path('config/limits.php'))['limit'])->toBe(4); });
test('rows of a folder',function (string $name,string $class) { expect($class)->toBe('Nobody'); })->with('names');
test('rows of a constant',function (string $name,int $number) { expect($number)->toBe(1); })->with(['b'=>ROUTES['second']]);
test('trait reference by name',function () { $box = new Billing\Box; $rows = []; $box->APPEND(rows: $rows, key: 'x'); expect($rows)->toBe([]); });
test('variable to fill',function () { $box = new Billing\Box; $rows = []; expect($box->fill($rows))->toBe(2); });
test('variable to fill by its name',function () { $box = new Billing\Box; $rows = []; expect($box->fill(rows: $rows))->toBe(2); });
test('variables to fill',function () { $box = new Billing\Box; $one = 'a'; $two = 'b'; expect($box->each('a',$one,$two))->toBe(2); });
test('list to fill',function () { $box = new Billing\Box; $list = ['a','b']; expect($box->each(...$list))->toBe(1); });
test('nullsafe to fill',function () { $box = new Billing\Box; $rows = []; $box?->fill($rows); expect($rows)->toBe([]); });
test('callable to fill',function () { $box = new Billing\Box; $fill = $box->fill(...); $rows = []; $fill($rows); expect($rows)->toBe([]); });
test('pair to fill',function () { $fill = [new Billing\Box,'fill']; $rows = []; $fill($rows); expect($rows)->toBe([]); });
test('partial mock to fill',function () { $box = Mockery::mock(Billing\Box::class)->makePartial(); $rows = []; $box->fill($rows); expect($rows)->toBe([]); });
test('mock of an object to fill',function () { $box = Mockery::mock(new Billing\Box); $rows = []; $box->fill($rows); expect($rows)->toBe([]); });
test('mock of a method beside the one to fill',function () { $box = Mockery::mock(Billing\Box::class.'[get]'); $rows = []; $box->fill($rows); expect($rows)->toBe([]); });
test('another text',function () { expect('Hello Ana')->toMatchSnapshot(); });
test('missing',function () { expect('Hello Ana')->toMatchSnapshot(); });
test('rows of a provider',function (array $draft) { expect($draft['title'])->toBe('x'); })->with(function (): array {
    $draft = ['title'=>'x'];
    return ['other'=>[[...$draft,'title'=>'y']]];
});
PHP
translate Less
if "$dest/Less/run" --test-threads=2 2>&1 | cat > "$dest/log"; then cat "$dest/log"; exit 1; fi
grep -q '0 passed; 24 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
# The variables that PHP cannot fill from here are refused by their name, and an array is not a callable of the application.
for refused in '3 reference parameter of Billing\Box::fill' '2 reference parameter of Billing\Box::each' \
    '1 reference parameter of Billing\Box::append' '1 Expected an application callable'; do
    test "$(grep -ciF "  ${refused#* }  " "$dest/log")" -eq "${refused%% *}" || { echo "expected $refused"; cat "$dest/log"; exit 1; }
done
# The others are filled as in PHP, so they are not empty: the lines of these cases.
for line in 23 26 27 28; do grep -qx "toBe at PHP line $line" "$dest/log" || { echo "missing: line $line"; cat "$dest/log"; exit 1; }; done
{
    echo '<?php'
    grep -E "^test\('(nullsafe|partial mock|mock of an object|mock of a method beside the one) to fill'" "$dest/tests/LessTest.php" | sed "s/toBe(\[\])/toBe(['x'])/"
} > "$dest/tests/FilledTest.php"
translate Filled
"$dest/Filled/run" --test-threads=2 2>&1 | cat > "$dest/log" || { cat "$dest/log"; exit 1; }
grep -q '4 passed; 0 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
