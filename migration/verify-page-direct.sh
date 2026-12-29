#!/usr/bin/env bash
# The cases that hold their page in PHP, translated with LARAVEL_TEST_BROWSER_ENGINE=direct: they run without
# Node, and each has a twin that must fail, on Playwright too. What the direct engine lacks is on Playwright
# from the start when the translator sees it. When only the page does, the case begins again there, or fails if it
# had a page open.
set -euo pipefail
cd "$(dirname "$0")/.."
autoload=$(realpath "${1:?Supply Composer autoload with Laravel, Mockery and Pest}")
unset UNIT_BROWSER_URL
dest=$(mktemp -d)
target="page_direct_$$"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$target".rs*' EXIT
mkdir -p "$dest"/{app,bootstrap/cache,config,resources/views,routes,public,storage/framework/{views,sessions,cache},tests/Browser,driver,bin,package}
ln -s "$(dirname "$autoload")" "$dest/vendor"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/composer.json"
cat > "$dest/tests/TestCase.php" <<'PHP'
<?php
namespace Tests;
abstract class TestCase extends \Illuminate\Foundation\Testing\TestCase {
    use \Package\Frames;
    protected function open(string $path, array $options = []) { return $this->visit($path, $options); }
    protected function inFrame($page, string $text): void { $page->withinFrame('#inner', fn ($frame) => $frame->assertSee($text)); }
    protected function byName($page, string $method, string $text): void { $page->{$method}('#inner', fn ($frame) => $frame->assertSee($text)); }
    protected function nested($page, string $text): void { $this->inFrame($page, $text); }
}
PHP
echo "<?php pest()->extend(Tests\\TestCase::class)->in('Browser'); if (class_exists(Pest\\Browser\\Playwright\\Playwright::class)) { Pest\\Browser\\Playwright\\Playwright::setTimeout(1_500); }" > "$dest/tests/Pest.php"
# A package that the translator doesn't read.
cat > "$dest/package/helpers.php" <<'PHP'
<?php
namespace Package;
trait Frames {
    protected function packageFrame($page, string $text): void { $page->withinFrame('#inner', fn ($frame) => $frame->assertSee($text)); }
    protected function packageOpen(string $path) { return $this->visit($path, ['reducedMotion'=>'reduce']); }
    protected function fails($page): bool { try { $this->packageFrame($page, 'Form'); return false; } catch (\Throwable) { return true; } }
}
PHP
cat > "$dest/boot.php" <<PHP
<?php
namespace Pest\Browser { if (!trait_exists(Browsable::class)) { trait Browsable {} } }
namespace {
function test(): object { return \$GLOBALS['case']; }
require '$autoload';
require '$dest/package/helpers.php';
require '$dest/tests/TestCase.php';
use Illuminate\Support\Facades\Route;
final class ExampleCase extends \Tests\TestCase {
    use \Pest\Browser\Browsable;
    public function createApplication() {
        \$app = \Illuminate\Foundation\Application::configure('$dest')->withExceptions()->withMiddleware()->create();
        \$app->make(\Illuminate\Contracts\Console\Kernel::class)->bootstrap();
        config(['app.key'=>'base64:'.base64_encode(str_repeat('k',32)),'session.driver'=>'array','cache.default'=>'array']);
        \$page = fn(string \$body) => '<!doctype html><html lang="en"><title>Shop</title><link rel="icon" href="data:,"><meta name="viewport" content="width=device-width">'.\$body;
        Route::middleware('web')->group(function () use (\$page) {
            Route::get('/form',fn() => \$page('<main><h1>Form</h1><label>Name <input id="name" name="name"></label><button onclick="out.textContent=event.shiftKey?\'shift\':(confirm(\'Sure?\')?\'yes\':\'no\')">Go</button><output id="out"></output></main>'));
            Route::get('/bad',fn() => \$page('<main><h1>Bad</h1><input id="name"></main><script>missing()</script>'));
            Route::get('/board',fn() => \$page('<style>div{width:90px;height:60px;border:1px solid}</style><div id="card" draggable="true">Card</div><div id="done"></div><script>card.ondragstart=e=>e.dataTransfer.setData("text","card");done.ondragover=e=>e.preventDefault();done.ondrop=e=>{e.preventDefault();done.append(card)}</script>'));
            Route::get('/framed',fn() => \$page('<h1>Outside</h1><iframe id="inner" src="/form"></iframe>'));
            Route::get('/count',function () { file_put_contents('$dest/visits','x',FILE_APPEND); cache()->increment('visits'); return \$GLOBALS['page'] ?? 'visits '.cache('visits'); });
        });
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
node=$(command -v node)
ln -s "$node" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0
export PEST_BROWSER_AXE_PATH="$PWD/baseline/vendor/pestphp/pest-plugin-browser/resources/js/axe.min.js"
export LARAVEL_TEST_BROWSER_SERVER=case LARAVEL_TEST_BROWSER_HELPERS="$dest/tests/Pest.php"
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"

# Each start of Node leaves a line here.
printf '#!/bin/sh\necho node >> "%s"\nexec "%s" "$@"\n' "$dest/started" "$node" > "$dest/bin/node"
chmod +x "$dest/bin/node"
suite() { # name of the file, engine
    rm -f -- "tests/$target".rs* "$dest/started"
    LARAVEL_TEST_BROWSER_ENGINE=$2 php migration/migrate.php "$dest/tests/Browser/$1Test.php" "tests/$target.rs" > "$dest/$1.json" 2> "$dest/$1.summary" ||
        { cat "$dest/$1.json" "$dest/$1.summary"; exit 1; }
    status=0
    PATH="$dest/bin:$PATH" cargo test --locked --test "$target" > "$dest/$1.log" 2>&1 || status=$?
}
show() { tail -80 "$dest/$1.log"; cat "$dest/$1.json" "$dest/$1.summary"; echo "$2"; exit 1; }

cat > "$dest/tests/Browser/GoodTest.php" <<'PHP'
<?php
test('fields and keys',function () {
    $this->open('/form')->assertTitle('Shop')->fill('name','Ana')->keys('#name',['End','Shift+KeyB'])->assertValue('name','AnaB')
        ->withKeyDown('Shift',fn ($page) => $page->click('Go'))->assertSeeIn('#out','shift')->assertNoSmoke();
});
test('a dialog that nobody answers',function () { $this->open('/form')->click('Go')->assertSeeIn('#out','no'); });
test('a drag',function () { $this->open('/board')->drag('#card','#done')->assertSeeIn('#done','Card'); });
test('a phone in the dark, in Madrid',function () {
    $page = $this->open('/form')->on()->iPhone15()->inDarkMode()->withLocale('es-ES')->withTimezone('Europe/Madrid')->geolocation(40.4,-3.7)->withUserAgent('Tester/1.0')->assertSee('Form');
    expect($page->script('[screen.width, devicePixelRatio, navigator.language, new Date(0).getHours(), navigator.userAgent, matchMedia("(prefers-color-scheme: dark)").matches]'))
        ->toBe([390,3,'es-ES',1,'Tester/1.0',true]);
    expect($page->script('new Promise(done => navigator.geolocation.getCurrentPosition(at => done(at.coords.latitude)))'))->toBe(40.4);
});
test('two pages',function () {
    $one = $this->open('/form'); $two = $this->open('/board');
    $one->fill('name','Ana'); $two->assertSee('Card'); $one->assertValue('name','Ana');
});
test('accessible',function () { $this->open('/form')->assertNoAccessibilityIssues(); });
test('locators',function () {
    $page = $this->open('/form')->assertSee('Form');
    $page->page()->locator('#name')->fill('Eva');
    expect($page->page()->locator('main')->getByLabel('Name')->inputValue())->toBe('Eva');
    expect($page->page()->getByRole('button',['name'=>'Go'])->count())->toBe(1);
});
test('a quiet network and a picture',function () { $this->open('/form')->waitForEvent('networkidle')->screenshot()->screenshotElement('#name')->assertSee('Form'); });
PHP
cat > "$dest/tests/Browser/BadTest.php" <<'PHP'
<?php
test('fields and keys',function () { $this->open('/form')->fill('name','Ana')->keys('#name',['End','Shift+KeyB'])->assertValue('name','Anab'); });
test('a key that is up again',function () { $this->open('/form')->withKeyDown('Shift',fn ($page) => $page->assertSee('Form'))->click('Go')->assertSeeIn('#out','shift'); });
test('a dialog that nobody answers',function () { $this->open('/form')->click('Go')->assertSeeIn('#out','yes'); });
test('a drag',function () { $this->open('/board')->drag('#done','#card')->assertSeeIn('#done','Card'); });
test('a phone in the dark, in Madrid',function () { expect($this->open('/form')->on()->iPhone15()->withTimezone('Europe/Madrid')->assertSee('Form')->script('new Date(0).getHours()'))->toBe(0); });
test('two pages',function () { $one = $this->open('/form'); $two = $this->open('/form'); $one->fill('name','Ana'); $two->assertValue('name','Ana'); });
test('accessible',function () { $this->open('/bad')->assertNoAccessibilityIssues(); });
test('an error of a script',function () { $this->open('/bad')->assertNoJavaScriptErrors(); });
test('locators',function () { expect($this->open('/form')->assertSee('Form')->page()->locator('#name')->isVisible())->toBeFalse(); });
test('an element to picture',function () { $this->open('/form')->screenshotElement('#absent')->assertSee('Form'); });
PHP
suite Good direct
test "$status" = 0 && grep -q '8 passed; 0 failed' "$dest/Good.log" || show Good 'every case of GoodTest had to pass'
grep -q '^Browser engines: 8 tests on the direct engine, 0 on Playwright' "$dest/Good.summary" || show Good 'every case of GoodTest is for the direct engine'
test ! -e "$dest/started" || show Good 'a case of the direct engine started Node'
suite Good playwright
test "$status" = 0 && grep -q '8 passed; 0 failed' "$dest/Good.log" && test -e "$dest/started" || show Good 'every case of GoodTest had to pass on Playwright'
for engine in direct playwright; do
    suite Bad "$engine"
    test "$status" != 0 && grep -q '0 passed; 10 failed' "$dest/Bad.log" || show Bad "every case of BadTest had to fail on $engine"
    if [[ $engine == direct && -e "$dest/started" ]]; then show Bad 'a case that fails is not for another engine'; fi
done

# What the translator sees that the direct engine lacks, in the case or in the code of the project that it reaches.
cat > "$dest/tests/Browser/GapsTest.php" <<'PHP'
<?php
test('a frame',function () { $this->open('/framed')->withinFrame('#inner',fn ($frame) => $frame->assertSee('Form')); });
test('a frame two helpers away',function () { $this->nested($this->open('/framed')->assertSee('Outside'),'Form'); });
test('a method in a text',function () { $this->byName($this->open('/framed')->assertSee('Outside'),'withinFrame','Form'); });
test('a place',function () { $this->open('/form')->assertVisible('input:near(button)'); });
test('a slow click',function () { $this->open('/form')->click('Go',['delay'=>10])->assertSee('Form'); });
test('an option',function () { $this->open('/form')->assertSee('Form'); visit('/form',['reducedMotion'=>'reduce'])->assertSee('Form'); });
test('nothing of that',function () { $this->open('/framed')->assertSee('Outside'); });
PHP
suite Gaps direct
test "$status" = 0 && grep -q '7 passed; 0 failed' "$dest/Gaps.log" || show Gaps 'every case of GapsTest had to pass'
python3 - "$dest/Gaps.json" <<'PYTHON'
import json, sys
found = {case["pest_name"]: case.get("engine_reason", case["engine"]) for case in json.load(open(sys.argv[1]))["cases"]}
expected = {"a frame": "withinFrame", "a frame two helpers away": "withinFrame", "a method in a text": "withinFrame", "a place": "the selector input:near(button)",
    "a slow click": "a click with delay", "an option": "the context option reducedMotion", "nothing of that": "direct"}
if found != expected:
    raise SystemExit(f"unexpected engines: {found}")
PYTHON
! grep -q 'begins again' "$dest/Gaps.log" || show Gaps 'the translator had to see the gaps'

# What it can't see: the code of a package, and a selector that comes from the page. Without a page open, the first
# start has no result and the second one is a whole case on Playwright. With one, the case fails, whatever the test
# does with it, and the application is not asked twice.
cat > "$dest/tests/Browser/LateTest.php" <<'PHP'
<?php
test('good: a package opens the page',function () { $this->packageOpen('/form')->assertSee('Form'); });
test('bad: a package opens the page',function () { $this->packageOpen('/form')->assertSee('Absent'); });
test('stops: a package',function () { $page = $this->open('/count')->assertSee('visits 1'); $this->packageFrame($page->navigate('/framed'),'Form'); });
test('good: a package, with the comment',function () {
    // browser-engine: playwright
    $page = $this->open('/framed')->assertSee('Outside'); $this->packageFrame($page,'Form');
});
test('stops: a second page',function () { $this->open('/form')->assertSee('Form'); $this->packageOpen('/form')->assertSee('Form'); });
test('stops: a selector of the page',function () { $page = $this->open('/form'); $page->assertVisible($page->script('"input" + ":near" + "(button)"')); });
test('stops: a failure that the test takes',function () { $page = $this->open('/framed')->assertSee('Outside'); expect($this->fails($page))->toBeTrue(); });
test('bad: before the gap',function () { $page = $this->open('/framed')->assertSee('Absent'); $this->packageFrame($page,'Form'); });
PHP
rm -f "$dest/visits"
suite Late direct
grep -q '2 passed; 6 failed' "$dest/Late.log" && ! grep -q '^test .*good.*FAILED' "$dest/Late.log" || show Late 'two cases of LateTest had to pass and six to fail'
test "$(wc -c < "$dest/visits" | tr -d ' ')" = 1 || show Late 'a case with a page open asked the application twice'
python3 - "$dest/Late.json" "$dest/Late.log" <<'PYTHON'
import json, sys
log = open(sys.argv[2]).read()
for case in json.load(open(sys.argv[1]))["cases"]:
    name, path = case["pest_name"], case["rust"].replace("::php", "")
    if (case["engine"] != "direct") != ("comment" in name):
        raise SystemExit(f"{name} is on {case['engine']} from the start")
    if (f"{path}::php ... ok" in log.replace("\r", "")) != name.startswith("good"):
        raise SystemExit(f"{name} ended in another way\n{log}")
    if (f"{name}: the direct engine lacks" in log) != (name.startswith("stops") or "opens" in name):
        raise SystemExit(f"{name}: what it lacks is said when something is missing\n{log}")
    begins = any(line.startswith(f"{name}: ") and "begins again on Playwright" in line for line in log.splitlines())
    if begins != ("opens" in name):
        raise SystemExit(f"{name}: only a case without a page open begins again\n{log}")
PYTHON
echo "Verified the pages of PHP on the direct engine"
