#!/usr/bin/env bash
# `unit --browser-page` without UNIT_BROWSER_URL: the case serves its own application to the browser. A page
# sees the state of the test, and each case that must fail does so for its own reason.
set -euo pipefail
cd "$(dirname "$0")/.."
autoload=$(realpath "${1:?Supply Composer autoload with Laravel, Mockery and PHPUnit}")
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
unset UNIT_BROWSER_URL
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
mkdir -p "$dest"/{app,bootstrap/cache,config,resources/views,routes,public,storage/framework/{views,sessions,cache},tests/Browser}
ln -s "$(dirname "$autoload")" "$dest/vendor"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
echo 'window.loaded="asset"' > "$dest/public/app.js"
cat > "$dest/tests/TestCase.php" <<'PHP'
<?php
namespace Tests;
abstract class TestCase extends \Illuminate\Foundation\Testing\TestCase {
    protected function assertStored(string $name): void { expect(cache('name'))->toBe($name); $this->assertNotSame('',$name); }
    protected function open(string $name) { return $this->visit(route('hello',['name'=>$name])); }
}
final class Pages {
    public static function saved(): \Pest\Browser\Api\AwaitableWebpage { return test()->visit('/saved')->assertPathIs('/saved'); }
}
PHP
echo "<?php pest()->extend(Tests\\TestCase::class)->group('browser')->in('Browser'); if (class_exists(Pest\\Browser\\Playwright\\Playwright::class)) { Pest\\Browser\\Playwright\\Playwright::setTimeout(2_000); }" > "$dest/tests/Pest.php"
cat > "$dest/boot.php" <<PHP
<?php
function test(): object { return \$GLOBALS['case']; }
require '$autoload';
require '$dest/tests/TestCase.php';
use Illuminate\Http\Request;
use Illuminate\Support\Facades\Route;
final class ExampleCase extends \Tests\TestCase {
    use \Pest\Browser\Browsable;
    public function createApplication() {
        \$app = \Illuminate\Foundation\Application::configure('$dest')->withExceptions()->withMiddleware()->create();
        \$app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
        config(['app.key'=>'base64:'.base64_encode(str_repeat('k',32)),'session.driver'=>'array','cache.default'=>'array']);
        \$page = fn(string \$body) => '<!doctype html><link rel="icon" href="data:,">'.\$body;
        Route::middleware('web')->group(function () use (\$page) {
            Route::get('/hello/{name}',fn(string \$name) => \$page("<h1>Hello \$name</h1><p>".cache('greeting','nothing').'</p>'))->name('hello');
            Route::get('/form',fn() => \$page('<form method="post" action="'.route('save').'"><input type="hidden" name="_token" value="'.csrf_token().'"><input name="name"><button>Save</button></form>'))->name('form');
            Route::post('/form',function (Request \$request) { cache(['name'=>\$request->input('name')]); return redirect()->route('saved')->with('status','saved '.\$request->input('name')); })->name('save');
            Route::get('/saved',fn() => \$page('<p id="status">'.session('status','no session').'</p>'))->name('saved');
            Route::get('/me',fn() => \$page('User '.(auth()->id() ?? 'nobody')));
            Route::get('/broken',fn() => throw new RuntimeException('broken on purpose'));
            Route::get('/asset',fn() => \$page('<script src="'.asset('app.js').'"></script>'));
        });
        Route::getRoutes()->refreshNameLookups();
        return \$app;
    }
    public function scenario(): void {}
    public function start(): static { \$this->setUp(); return \$this; }
}
(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
return \$GLOBALS['case'] = (new ExampleCase('scenario'))->start();
PHP
export UNIT_BOOTSTRAP="$dest/boot.php" APP_ENV=testing DB_CONNECTION=sqlite DB_DATABASE=:memory:
translate() {
    php migration/unit.php "$dest/tests/Browser/$1Test.php" "$dest/$1" "$dest/tests/Pest.php" --browser-page --sources="$dest/tests" ||
        { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
cat > "$dest/tests/Browser/GoodTest.php" <<'PHP'
<?php
use Pest\Browser\Playwright\Playwright;

test('the time that Pest.php gives',function () { expect(Playwright::timeout())->toBe(2000); visit('/saved')->assertPathIs('/saved'); });
test('the page reads what the test changed',function () {
    cache(['greeting'=>'from the test']);
    $page = visit(route('hello',['name'=>'Ana']))->assertSee('Hello Ana')->assertSee('from the test')->assertRoute('hello',['name'=>'Ana']);
    cache(['greeting'=>'changed later']);
    $page->refresh()->assertSee('changed later')->navigate(route('hello',['name'=>'Luis']))->assertSee('Hello Luis')->assertPathIs('/hello/Luis');
});
test('a form keeps its session, and the test reads what it wrote',function () {
    $this->visit('/form')->fill('name','Ana')->press('Save')->assertPathIs('/saved')->assertSeeIn('#status','saved Ana');
    $this->assertStored('Ana');
});
test('arrow',fn () => $this->visit(url('/saved'))->assertSee('no session'));
test('the user of the test',function () {
    $this->actingAs(new Illuminate\Auth\GenericUser(['id'=>7]));
    visit('/me')->assertSee('User 7');
});
test('a request that fails',function () { visit('/broken')->assertPathIs('/broken')->assertDontSee('broken on purpose'); });
test('pages that code of the project opens',function () { $this->open('Eva')->assertSee('Hello Eva'); Tests\Pages::saved()->assertSee('no session'); });
test('a response in the same case',function () { $this->get('/me')->assertOk()->assertSee('User nobody'); visit('/me')->assertSee('User nobody'); });
test('a method that the test computes',function () { $page = visit('/saved'); foreach (['assertPresent'=>'#status','assertMissing'=>'#other'] as $check=>$selector) $page->{$check}($selector); $page->assertPathIs('/saved'); });
test('an asset',function () { expect(visit('/asset')->script('window.loaded'))->toBe('asset'); });
test('nobody after another case',function () { visit('/me')->assertSee('User nobody')->assertDontSee('User 7'); });
PHP
translate Good
"$dest/Good/run" --test-threads=2 > "$dest/Good/log" 2>&1 || { cat "$dest/Good/log"; exit 1; }
grep -q '11 passed; 0 failed' "$dest/Good/log"

# Each case fails, for the reason after its name.
cat > "$dest/tests/Browser/BadTest.php" <<'PHP'
<?php
test('text',function () { cache(['greeting'=>'one']); visit(route('hello',['name'=>'Ana']))->assertSee('two'); });
test('route',function () { visit(route('hello',['name'=>'Ana']))->assertRoute('hello',['name'=>'Luis']); });
test('stored',function () { visit('/form')->fill('name','Ana')->press('Save')->assertPathIs('/saved'); $this->assertStored('Luis'); });
test('opened',function () { Tests\Pages::saved()->assertSee('session of another'); });
test('response',function () { $this->get('/me')->assertOk()->assertSee('User 9'); });
test('computed',function () { $page = visit('/saved'); foreach (['assertPresent'=>'#gone'] as $check=>$selector) $page->{$check}($selector); $page->assertPathIs('/saved'); });
test('user',function () { $this->actingAs(new Illuminate\Auth\GenericUser(['id'=>7])); visit('/me')->assertSee('User 8'); });
test('arrow',fn () => $this->visit(url('/saved'))->assertSee('saved'));
test('foreign',function () { visit('https://example.com/')->assertSee('Example'); });
test('undefined',function () { visit(route('missing'))->assertSee('Hello'); });
test('broken',function () { visit('/broken')->assertSee('Hello'); });
test('unhandled',function () { $this->withoutExceptionHandling(); visit('/broken')->assertPathIs('/broken'); });
PHP
translate Bad
"$dest/Bad/run" --test-threads=2 > "$dest/Bad/log" 2>&1 && { echo 'every case of BadTest had to fail'; exit 1; }
grep -q '0 passed; 12 failed' "$dest/Bad/log" || { cat "$dest/Bad/log"; exit 1; }
for reason in 'see text \[two\]' 'expected path \[/hello/Luis\]' 'two strings are identical' 'see text \[User 8\]' 'see text \[saved\]' 'User 9' '\[#gone\]' 'see text \[session of another\]' \
    'Expected a URL of the application: https://example.com/' RouteNotFoundException 'threw RuntimeException: broken on purpose' 'PHP binding [0-9]* (RuntimeException)'; do
    grep -q -- "$reason" "$dest/Bad/log" || { cat "$dest/Bad/log"; echo "missing: $reason"; exit 1; }
done
echo "Verified the server of a browser case"
