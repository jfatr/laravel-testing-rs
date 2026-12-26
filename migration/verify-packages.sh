#!/usr/bin/env bash
# Tests that call the packages of the application: Livewire components, Inertia pages and Laravel's own
# checks of a response, each with cases that must fail.
set -euo pipefail
cd "$(dirname "$0")/.."
autoload=$(realpath "${1:?Supply Composer autoload with Laravel, Livewire, Inertia, Mockery and PHPUnit}")
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir -p "$dest"/{app,bootstrap/cache,config,resources/views/components,routes,storage/framework/{views,sessions,cache},tests}
ln -s "$(dirname "$autoload")" "$dest/vendor"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
cat > "$dest/app/Counter.php" <<'PHP'
<?php
namespace App;
class Counter extends \Livewire\Component {
    public int $count = 0;
    public string $name = '';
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
// PHPUnit reads its configuration to write what failed. `suite` builds it from phpunit.xml.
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
    untyped(Livewire::test(Counter::class))->assertHasErrors(['name'=>'required']);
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
if "$dest/Bad/run" --test-threads=2 > "$dest/log" 2>&1; then cat "$dest/log"; exit 1; fi
grep -q '0 passed; 11 failed' "$dest/log" || { cat "$dest/log"; exit 1; }
# They fail in the check and not for another reason, such as a component taken for a response.
if grep -E 'TypeError|ServiceException|must be of type|BadMethodCallException|Expected a Laravel' "$dest/log"; then exit 1; fi
# What each one says is what PHPUnit says in Pest.
for text in 'matches expected 4' 'Total 0</div>' 'event [added] was not fired' 'Component has no errors' 'status code [403]' \
    'missing expected key [errors]' 'Unexpected Inertia page component' 'unexpected error: name' '[users.0.name] does not match'; do grep -qiF "$text" "$dest/log" || { echo "missing: $text"; cat "$dest/log"; exit 1; }; done
