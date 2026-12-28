#!/usr/bin/env bash
# The pages of `unit --browser-page`: a synthetic context, and the same file in Pest Browser and translated.
# A generated file of this mode stands alone, so its pages are always of Node. With
# LARAVEL_TEST_BROWSER_ENGINE=direct this puts the host of the direct engine in the place of Node, to compare
# with Pest what the suites of `migrate` get with that option.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
reference=$(mktemp -d "$PWD/baseline/PageXXXXXX")
server=
trap 'if [[ -n "$server" ]]; then kill "$server" 2>/dev/null || true; fi; rm -rf -- "$dest" "$reference"' EXIT
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
node -e 'require("playwright")'
direct=
if [[ "${LARAVEL_TEST_BROWSER_ENGINE:-}" == direct ]]; then
    direct=1
    cargo build --quiet --locked --example page-host
    host=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/examples/page-host
    mkdir "$dest/bin"
    printf '#!/bin/sh\ncase "$1" in */page.cjs) exec "%s" "$2";; esac\nexec "%s" "$@"\n' "$host" "$(command -v node)" > "$dest/bin/node"
    chmod +x "$dest/bin/node"
fi
unset LARAVEL_TEST_BROWSER_ENGINE
cat > "$dest/server.cjs" <<'JS'
const pages={
    '/sample':'<input id="name"><button onclick="document.querySelector(\'output\').textContent=document.querySelector(\'input\').value">Send</button><output></output>',
    '/queries':'<div id="receipt"><p>Saved</p><p>Saved</p></div><input name="email">'+
        '<input type="radio" name="choice" value="a"><input type="radio" name="choice" value="b" checked>',
    '/many':'<p hidden>Beyond</p>'.repeat(100)+'<p>Beyond</p>',
    '/form':`<title>Form</title><h1 id="heading">Heading</h1>
<input id="name" name="full_name" data-test="name-box" data-kind="person"><textarea id="notes" name="notes"></textarea>
<select name="color"><option value="r">Red</option><option value="g">Green</option><option value="b">Blue</option></select>
<input type="checkbox" name="terms"><input type="checkbox" id="partial">
<input type="radio" name="size" value="S"><input type="radio" name="size" value="L"><input name="locked" disabled>
<button onclick="say('saved')">Save</button><button name="named-button" onclick="say('named')">Text</button><button disabled>Closed</button>
<button id="other" aria-label="Another" onmouseover="say('over')" oncontextmenu="say('menu')" onclick="say(event.shiftKey?'shift':'other')">Other</button>
<p onclick="say('first')">Repeated</p><p onclick="say('second')">Repeated</p><p id="hidden" style="display:none">Hidden text</p>
<section id="copies"><span hidden>Multiple</span><span>Multiple</span></section>
<ul id="list"><li>One</li><li>Two</li><li>Three</li></ul><a href="/late">Next page</a><output id="out"></output>
<script>const say=text=>document.querySelector('#out').textContent=text;document.querySelector('#partial').indeterminate=true</script>`,
    '/late':`<p id="early">Early</p><script>setTimeout(()=>{window.ready=true;document.querySelector('#early').remove();document.body.insertAdjacentHTML('beforeend','<p id="late">Arrived</p>')},400)</script>`,
    '/frames':'<iframe id="f" style="visibility:hidden" src="/copies"></iframe><iframe id="shown" src="/copies"></iframe>',
    '/copies':'<p>X</p><p>X</p>',
    '/framed':'<p>Outside</p><iframe id="inner" src="/form"></iframe>',
    '/state':'<textarea id="text"></textarea><a href="/file">Download</a><script src="/cached.js"></script>',
    '/broken':'<p>Broken</p><script>console.log("noise");missing()</script>',
}
const scripts={
    '/cached.js':'0',
    '/worker.js':`self.addEventListener('install',()=>self.skipWaiting());self.addEventListener('activate',event=>event.waitUntil(clients.claim()))
self.addEventListener('fetch',event=>{if(event.request.url.endsWith('/answer'))event.respondWith(new Response('worker'))})`,
}
const server=require('node:http').createServer((req,res)=>{
    const path=new URL(req.url,'http://x').pathname
    const body=pages[path]
    if (scripts[path]) return res.writeHead(200,{'content-type':'text/javascript','cache-control':'max-age=600'}).end(scripts[path])
    if (path==='/file') return res.writeHead(200,{'content-disposition':'attachment; filename="file.txt"'}).end('file')
    if (path==='/answer') return res.end('server')
    res.writeHead(body?200:404,{'content-type':'text/html'})
    res.end('<!doctype html><link rel="icon" href="data:,">'+(body??'Not found'))
})
server.listen(0,'127.0.0.1',()=>console.log('http://127.0.0.1:'+server.address().port))
JS
node "$dest/server.cjs" > "$dest/url" &
server=$!
for i in {1..100}; do if [[ -s "$dest/url" ]]; then break; fi; sleep .05; done
test -s "$dest/url"
export UNIT_BROWSER_URL=$(cat "$dest/url")
# It interrupts the reads of Playwright itself.
node migration/verify-page-queries.cjs
if [[ -n "$direct" ]]; then PATH="$dest/bin:$PATH"; fi
export UNIT_BOOTSTRAP="$dest/context.php"
cat > "$dest/context.php" <<'PHP'
<?php
return new class {
    protected function startUrl(): string { return '/sample'; }
    protected function waitForCondition(Pest\Browser\Api\Webpage $page, callable $condition): void {
        $page->page()->context()->addInitScript('window.setup = true');
        $shot=$page->page()->locator('body')->screenshot(['type'=>'jpeg','quality'=>60]);
        if (!str_starts_with(base64_decode($shot,true), "\xFF\xD8")) throw new RuntimeException('missing JPEG');
        if (!$condition()) {
            fwrite(STDERR,"condition failed\n");
            throw new RuntimeException('condition failed');
        }
    }
};
PHP
mkdir "$dest/scenarios"
cat > "$dest/scenarios/Scenario.php" <<'PHP'
<?php
namespace Tests\Browser\Samples;
use Closure;
final class Scenario {
    public static function run(): Closure {
        return function (): void {
            $test=$this;
            $page=visit($test->startUrl());
            $page->assertPathIs('/sample');
            $page->assertVisible('#name')->fill('#name','sample');
            $page->click('Send');
            $test->waitForCondition($page,fn(): bool=>$page->script('document.querySelector("output").textContent')==='sample');
            $page->assertNoJavaScriptErrors();
            expect($page->script('document.title'))->toBe('');
        };
    }
}
PHP
cat > "$dest/ExampleTest.php" <<'PHP'
<?php
use Tests\Browser\Samples\Scenario;
test('round trip',function(){ Scenario::run()->call($this); });
test('inactive',function(){ visit('/'); })->skip('disabled');
PHP
for variant in good bad; do
    if [[ $variant == bad ]]; then
        sed "s/==='sample'/==='wrong'/" "$dest/scenarios/Scenario.php" > "$dest/changed"
        mv "$dest/changed" "$dest/scenarios/Scenario.php"
    fi
    php migration/unit-batch.php "$dest/$variant" --browser-page --preserve-inactive --sources="$dest/scenarios" "$dest/ExampleTest.php" || { cat "$dest/$variant/report.json"; exit 1; }
    rustc --edition 2021 -Dwarnings "$dest/$variant/tests.rs" -o "$dest/$variant/run"
    status=0
    "$dest/$variant/run" > "$dest/$variant/log" 2>&1 || status=$?
    cat "$dest/$variant/log"
    if [[ $variant == good ]]; then
        test "$status" = 0
        grep -q '1 passed; 0 failed' "$dest/$variant/log"
        grep -q '1 ignored' "$dest/$variant/log"
    else
        test "$status" != 0
        grep -q 'condition failed' "$dest/$variant/log"
    fi
done

# The cases of a process share its browsers. The first one leaves all that a page can leave, and sees it. The
# others have the same origin and see nothing of it, after that case or at the same time.
cat > "$dest/StateTest.php" <<'PHP'
<?php
const STATE = <<<'JS'
    async () => [document.cookie, localStorage.length, sessionStorage.length, (await indexedDB.databases()).length, (await caches.keys()).length,
        (await navigator.serviceWorker.getRegistrations()).length, await (await fetch('/answer')).text(), window.name,
        (await navigator.permissions.query({name: 'geolocation'})).state].join()
    JS;
const CACHED = '() => performance.getEntriesByName(location.origin + "/cached.js")[0].transferSize === 0';
test('leaves its state',function () {
    $page=visit('/state')->geolocation(41.4,2.2);
    $page->script("async () => { document.cookie='left=1'; localStorage.left=sessionStorage.left='1'; window.name='left'; await caches.open('left');
        await new Promise((done,failed)=>{const open=indexedDB.open('left');open.onsuccess=done;open.onerror=failed});
        await navigator.serviceWorker.register('/worker.js'); await navigator.serviceWorker.ready; }");
    $page->fill('#text','left by a case')->keys('#text',['ControlOrMeta+a','ControlOrMeta+c'])->fill('#text','')->keys('#text','ControlOrMeta+v')->assertValue('#text','left by a case');
    $page->click('Download');
    expect($page->navigate('/state')->script(STATE))->toBe('left=1,1,1,1,1,1,worker,left,granted');
    expect($page->script(CACHED))->toBeTrue();
});
foreach (['once','twice','again'] as $n) test("finds nothing $n",function () {
    $page=visit('/state');
    expect($page->script(STATE))->toBe(',0,0,0,0,0,server,,prompt');
    expect($page->script(CACHED))->toBeFalse();
    $page->click('#text')->keys('#text','ControlOrMeta+v')->assertValue('#text','');
});
PHP
php migration/unit-batch.php "$dest/state" --browser-page "$dest/StateTest.php" || { cat "$dest/state/report.json"; exit 1; }
rustc --edition 2021 -Dwarnings "$dest/state/tests.rs" -o "$dest/state/run"
"$dest/state/run" > "$dest/state/log" 2>&1 || { cat "$dest/state/log"; exit 1; }
grep -q '4 passed; 0 failed' "$dest/state/log"
for turn in {1..5}; do
    "$dest/state/run" --test-threads=4 > "$dest/state/log" 2>&1 || { cat "$dest/state/log"; exit 1; }
done
# The control: a clipboard with something left in it does reach the next cases, so they share its browser.
if [[ -z "$direct" ]]; then
    sed -i.bak "s/setData('text\/plain', '')/setData('text\/plain', 'left by a case')/" "$dest/state/page.cjs"
    "$dest/state/run" > "$dest/state/log" 2>&1 && { echo 'the cases do not share a browser'; exit 1; }
    grep -q '1 passed; 3 failed' "$dest/state/log" && ! grep -q '^case_f0_0: ' "$dest/state/log" || { cat "$dest/state/log"; exit 1; }
fi

# Every method, against Pest Browser itself: both have to agree case by case.
sed "s|BASE|'$UNIT_BROWSER_URL'|g" migration/fixtures/BrowserPageRules.php > "$reference/RulesTest.php"
echo '<?php pest()->browser()->inChrome()->timeout(1_500);' > "$reference/Pest.php"
(cd baseline && php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$(basename "$reference")" "$(basename "$reference")/RulesTest.php" \
    --colors=never --no-coverage --log-junit "$dest/reference.xml") > "$dest/pest.log" 2>&1 || true
php migration/unit-batch.php "$dest/rules" --browser-page --helper="$reference/Pest.php" "$reference/RulesTest.php" || { cat "$dest/rules/report.json"; exit 1; }
rustc --edition 2021 -Dwarnings "$dest/rules/tests.rs" -o "$dest/rules/run"
("$dest/rules/run" --test-threads=4 2>&1 || true) | cat > "$dest/rules/log" # one writer
python3 - "$dest" "$direct" <<'PYTHON'
import json, re, sys
import xml.etree.ElementTree as ET
from pathlib import Path

directory = Path(sys.argv[1])
pest = {}
for case in ET.parse(directory / "reference.xml").iter("testcase"):
    pest[re.sub(r"[`→ ]+", " ", case.get("name")).strip()] = not {"failure", "error"} & {child.tag for child in case}
log = (directory / "rules/log").read_text()
failed = set(re.findall(r"(case_f\d+_\d+): ", log))
rust = {re.sub(r"[`→ ]+", " ", case["name"]).strip(): case["rust"] not in failed
        for case in json.loads((directory / "rules/report.json").read_text())["cases"]}
total = re.search(r"(\d+) passed; (\d+) failed", log)
if len(pest) != 56 or pest.keys() != rust.keys() or not total or int(total[1]) + int(total[2]) != len(rust) or int(total[2]) != len(failed):
    raise SystemExit(f"incomplete comparison: {len(pest)} in Pest, {len(rust)} translated\n{pest.keys() ^ rust.keys()}\n{log[-2000:]}")
wrong = [name for name, passed in pest.items() if passed != name.startswith("accepts")]
# In a suite of `migrate` these begin again on Playwright. This host has nothing to begin them again.
lacking = {"accepts a selector entering a visible frame", "accepts inside a frame"} if sys.argv[2] else set()
if len(re.findall("The direct engine lacks", log)) < len(lacking) or any(rust[name] for name in lacking):
    raise SystemExit("the direct engine has frames now")
different = [name for name in pest if pest[name] != rust[name] and name not in lacking]
if wrong or different:
    print((directory / "pest.log").read_text()[-6000:], log[-6000:], sep="\n")
    raise SystemExit(f"unexpected in Pest: {wrong}\ndifferent when translated: {different}")
print(f"Verified {len(pest) - len(lacking)} cases of a page against Pest Browser")
PYTHON
