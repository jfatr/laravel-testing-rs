#!/usr/bin/env bash
# A browser case that serves its own application: `unit --browser-page` without UNIT_BROWSER_URL, and the
# suites of `migrate` and `batch` with LARAVEL_TEST_BROWSER_SERVER=case. A page sees the state of the test, and
# each case that must fail does so for its own reason. With LARAVEL_TEST_BROWSER_ENGINE=direct the pages that
# Rust drives are of the direct engine.
set -euo pipefail
cd "$(dirname "$0")/.."
autoload=$(realpath "${1:?Supply Composer autoload with Laravel, Mockery and PHPUnit}")
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
unset UNIT_BROWSER_URL
dest=$(mktemp -d)
target="browser_case_$$"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$target".rs*' EXIT
mkdir -p "$dest"/{app,bootstrap/cache,config,resources/views,routes,public,storage/framework/{views,sessions,cache},tests/Browser}
ln -s "$(dirname "$autoload")" "$dest/vendor"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
echo 'window.loaded="asset"' > "$dest/public/app.js"
cat > "$dest/tests/TestCase.php" <<'PHP'
<?php
namespace Tests;
abstract class TestCase extends \Illuminate\Foundation\Testing\TestCase {
    protected function assertStored(string $name): void { expect(cache('name'))->toBe($name); $this->assertNotSame('',$name); }
    public function withoutExceptionHandling(array $except = []) { return parent::withoutExceptionHandling($except); }
    protected function open(string $name) { return $this->visit(route('hello',['name'=>$name])); }
}
final class Pages {
    public static function saved(): \Pest\Browser\Api\AwaitableWebpage { return test()->visit('/saved')->assertPathIs('/saved'); }
}
PHP
echo "<?php pest()->extend(Tests\\TestCase::class)->group('browser')->in('Browser'); if (class_exists(Pest\\Browser\\Playwright\\Playwright::class)) { Pest\\Browser\\Playwright\\Playwright::setTimeout(3_000); }" > "$dest/tests/Pest.php"
cat > "$dest/boot.php" <<PHP
<?php
namespace Pest\Browser { if (!trait_exists(Browsable::class)) { trait Browsable {} } }
namespace {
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
            Route::get('/slow',fn() => \$page('<p id="wait"></p><script>setTimeout(()=>fetch("/done"),400)</script>'));
            Route::get('/late',fn() => \$page('<ul></ul><button disabled>Go</button><button data-test="again">Again</button><input name="state"><output id="out"></output><script>setTimeout(()=>{'.
                'window.items=[1,2];document.querySelector("ul").innerHTML="<li>1</li><li>2</li>";document.querySelector("ul").dataset.size=2;const input=document.querySelector("input");input.value="on";'.
                'const [go,again]=document.querySelectorAll("button"),out=document.querySelector("output");go.disabled=false;go.onclick=()=>out.textContent=input.value;again.onclick=()=>out.textContent+=" again";window.ready=true},700)</script>'));
            Route::get('/where',fn() => \$page('<p id="host">'.request()->getHost().'</p>'))->name('where');
            Route::get('/tick',fn() => 'tick')->name('tick');
            Route::get('/ticks',fn() => \$page('<script>window.ticks=window.wrong=0;(async()=>{while(ticks+wrong<200){const answer=await fetch("/tick");answer.ok?ticks++:wrong++}})()</script>'));
            Route::get('/done',function () { cache(['slow'=>'done']); return 'done'; });
            Route::get('/calls',fn() => \$page('<p id="wait"></p><script>fetch("/broken").finally(()=>document.querySelector("p").textContent="called")</script>'));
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
}
PHP
export UNIT_BOOTSTRAP="$dest/boot.php" APP_ENV=testing TELESCOPE_ENABLED=false DB_CONNECTION=sqlite DB_DATABASE=:memory:
translate() {
    php migration/unit.php "$dest/tests/Browser/$1Test.php" "$dest/$1" "$dest/tests/Pest.php" --browser-page --sources="$dest/tests" ||
        { cat "$dest/$1/report.json"; exit 1; }
    rustc --edition 2021 --test -D warnings "$dest/$1/tests.rs" -o "$dest/$1/run"
}
cat > "$dest/tests/Browser/GoodTest.php" <<'PHP'
<?php
use Pest\Browser\Playwright\Playwright;
use function Amp\delay;

test('the time that Pest.php gives',function () { expect(Playwright::timeout())->toBe(3000); visit('/saved')->assertPathIs('/saved'); });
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
test('a wait that lets the page work',function () {
    $page = visit('/slow');
    $page->assertPresent('#wait');
    expect(cache('slow'))->toBeNull();
    delay(1);
    expect(cache('slow'))->toBe('done');
});
test('what the page shows later',function () {
    visit('/late')->assertScript('window.ready',true)->assertCount('ul > li',2)->assertButtonEnabled('Go')->assertValue('state','on')->assertAttribute('[data-size]','data-size','2')
        ->fill('state','off')->click('Go')->assertSeeIn('#out','off')->press('@again')->assertSeeIn('#out','off again');
    expect(visit('/late')->script('() => window.items.length'))->toBe(2);
});
test('a closure of the test in every request',function () {
    $seen = 0;
    Illuminate\Support\Facades\Event::listen(Illuminate\Routing\Events\RouteMatched::class,function ($event) use (&$seen) {
        if ($event->route->getName()==='tick') ++$seen;
    });
    $page = visit('/ticks');
    foreach (range(1,120) as $n) { cache(["n$n"=>$n]); expect(cache("n$n"))->toBe($n); }
    $page->assertScript('window.ticks > 20',true)->assertScript('window.wrong',0);
    expect($seen)->toBeGreaterThan(20);
});
test('an asset',function () { expect(visit('/asset')->script('window.loaded'))->toBe('asset'); });
test('a URL after a visit of another host',function () {
    $page = visit('/where')->withHost('acme.localhost')->assertSeeIn('#host','acme.localhost');
    $page->navigate(route('where',['n'=>1]))->assertSeeIn('#host','acme.localhost')->assertQueryStringHas('n','1');
});
test('nobody after another case',function () { visit('/me')->assertSee('User nobody')->assertDontSee('User 7'); });
PHP
translate Good
"$dest/Good/run" --test-threads=2 >> "$dest/Good/log" 2>&1 || { cat "$dest/Good/log"; exit 1; }
grep -q '15 passed; 0 failed' "$dest/Good/log"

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
test('late',function () { visit('/late')->assertCount('ul > li',3); });
test('late value',function () { visit('/late')->assertScript('window.ready',false)->assertValue('state','off'); });
test('foreign',function () { visit('https://example.com/')->assertSee('Example'); });
test('undefined',function () { visit(route('missing'))->assertSee('Hello'); });
test('broken',function () { visit('/broken')->assertSee('Hello'); });
test('unhandled',function () { $this->withoutExceptionHandling(); visit('/broken')->assertPathIs('/broken'); });
PHP
translate Bad
"$dest/Bad/run" --test-threads=2 >> "$dest/Bad/log" 2>&1 && { echo 'every case of BadTest had to fail'; exit 1; }
grep -q '0 passed; 14 failed' "$dest/Bad/log" || { cat "$dest/Bad/log"; exit 1; }
for reason in 'see text \[two\]' 'expected path \[/hello/Luis\]' 'two strings are identical' 'see text \[User 8\]' 'see text \[saved\]' 'User 9' '\[#gone\]' 'see text \[session of another\]' \
    'Expected a URL of the application: https://example.com/' RouteNotFoundException 'threw RuntimeException: broken on purpose' 'PHP binding [0-9]* (RuntimeException)'; do
    grep -q -- "$reason" "$dest/Bad/log" || { cat "$dest/Bad/log"; echo "missing: $reason"; exit 1; }
done

# The same two files as suites of the browser runner. Rust drives the page of a case that it can translate
# whole, and the page of the others is the one above.
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0
export LARAVEL_TEST_BROWSER_SERVER=case LARAVEL_TEST_BROWSER_HELPERS="$dest/tests/Pest.php"
sed -i.bak -e '/^use function/d' -e 's/^    delay(1);/    $page->wait(1);/' "$dest/tests/Browser/GoodTest.php"
cat >> "$dest/tests/Browser/GoodTest.php" <<'PHP'
test('handled',function () { visit('/calls')->assertSee('called')->assertPathIs('/calls'); }); test('same line',function () { $this->open('Eva')->assertSee('Hello Eva'); });
PHP
echo "test('later',function () { visit('/me')->assertSee('User'); })->todo();" >> "$dest/tests/Browser/GoodTest.php"
suite() {
    rm -f -- "tests/$target".rs*
    php migration/migrate.php "$dest/tests/Browser/$1Test.php" "tests/$target.rs" --preserve-inactive > "$dest/$1.json" || { cat "$dest/$1.json"; exit 1; }
    status=0
    cargo test --locked --test "$target" >> "$dest/$1.log" 2>&1 || status=$?
}
suite Good
test "$status" = 0 && grep -q '17 passed; 0 failed; 1 ignored' "$dest/Good.log" || { tail -80 "$dest/Good.log"; exit 1; }
python3 - "$dest/Good.json" <<'PYTHON'
import json, os, sys
pages = [case.get("page", "rust") for case in json.loads(open(sys.argv[1]).read())["cases"]]
if "php" not in pages or "rust" not in pages:
    raise SystemExit(f"expected both kinds of page: {pages}")
engines = [case.get("engine") for case in json.loads(open(sys.argv[1]).read())["cases"]]
if ("direct" in engines) != (os.environ.get("LARAVEL_TEST_BROWSER_ENGINE") == "direct"):
    raise SystemExit(f"unexpected engines: {engines}")
PYTHON
# The runner lists a declaration that is not active, and does not run it.
cargo run --quiet --locked -- laravel-test --suite "$target" --backend php --workers 2 > "$dest/runner.log" 2>&1 || { tail -40 "$dest/runner.log"; exit 1; }
cat >> "$dest/tests/Browser/BadTest.php" <<'PHP'
test('unhandled call',function () { $this->withoutExceptionHandling(); visit('/calls')->assertSee('called'); });
test('same line, Rust',function () { visit('/saved')->assertSee('session of another'); }); test('same line, PHP',function () { $this->open('Eva')->assertSee('Hello Luis'); });
PHP
suite Bad
test "$status" != 0 && grep -q '0 passed; 17 failed' "$dest/Bad.log" || { tail -80 "$dest/Bad.log"; exit 1; }
# Rust drives the page of these, and the application still tells its failure at the end.
python3 - "$dest/Bad.json" "$dest/Bad.log" <<'PYTHON'
import json, sys
cases = json.loads(open(sys.argv[1]).read())["cases"]
log = open(sys.argv[2]).read()
for name in ["unhandled", "unhandled call", "same line, Rust"]:
    case = next(case for case in cases if case["pest_name"] == name)
    if case.get("page") == "php":
        raise SystemExit(f"Rust had to drive the page of {name}")
    if name.startswith("unhandled") and "PHP teardown (RuntimeException)" not in log.split(f"---- {case['rust']}", 1)[-1].split("\n---- ", 1)[0]:
        raise SystemExit(f"{name} failed for another reason\n{log}")
PYTHON
echo "Verified the server of a browser case"
