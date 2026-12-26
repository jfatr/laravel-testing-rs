#!/usr/bin/env bash
# The pages of `unit --browser-page`: a synthetic context, and the same file in Pest Browser and translated.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
reference=$(mktemp -d "$PWD/baseline/PageXXXXXX")
server=
trap 'if [[ -n "$server" ]]; then kill "$server" 2>/dev/null || true; fi; rm -rf -- "$dest" "$reference"' EXIT
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
node -e 'require("playwright")'
cat > "$dest/server.cjs" <<'JS'
const pages={
    '/sample':'<input id="name"><button onclick="document.querySelector(\'output\').textContent=document.querySelector(\'input\').value">Send</button><output></output>',
    '/form':`<title>Form</title><h1 id="heading">Heading</h1>
<input id="name" name="full_name" data-test="name-box" data-kind="person"><textarea id="notes" name="notes"></textarea>
<select name="color"><option value="r">Red</option><option value="g">Green</option><option value="b">Blue</option></select>
<input type="checkbox" name="terms"><input type="checkbox" id="partial">
<input type="radio" name="size" value="S"><input type="radio" name="size" value="L"><input name="locked" disabled>
<button onclick="say('saved')">Save</button><button name="named-button" onclick="say('named')">Text</button><button disabled>Closed</button>
<button id="other" aria-label="Another" onmouseover="say('over')" oncontextmenu="say('menu')" onclick="say(event.shiftKey?'shift':'other')">Other</button>
<p onclick="say('first')">Repeated</p><p onclick="say('second')">Repeated</p><p id="hidden" style="display:none">Hidden text</p>
<ul id="list"><li>One</li><li>Two</li><li>Three</li></ul><a href="/late">Next page</a><output id="out"></output>
<script>const say=text=>document.querySelector('#out').textContent=text;document.querySelector('#partial').indeterminate=true</script>`,
    '/late':`<p id="early">Early</p><script>setTimeout(()=>{window.ready=true;document.querySelector('#early').remove();document.body.insertAdjacentHTML('beforeend','<p id="late">Arrived</p>')},400)</script>`,
    '/framed':'<p>Outside</p><iframe id="inner" src="/form"></iframe>',
    '/broken':'<p>Broken</p><script>console.log("noise");missing()</script>',
}
const server=require('node:http').createServer((req,res)=>{
    const body=pages[new URL(req.url,'http://x').pathname]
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

# Every method, against Pest Browser itself: both have to agree case by case.
sed "s|BASE|'$UNIT_BROWSER_URL'|g" migration/fixtures/BrowserPageRules.php > "$reference/RulesTest.php"
echo '<?php pest()->browser()->inChrome()->timeout(1_500);' > "$reference/Pest.php"
(cd baseline && php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$(basename "$reference")" "$(basename "$reference")/RulesTest.php" \
    --colors=never --no-coverage --log-junit "$dest/reference.xml") > "$dest/pest.log" 2>&1 || true
php migration/unit-batch.php "$dest/rules" --browser-page --helper="$reference/Pest.php" "$reference/RulesTest.php" || { cat "$dest/rules/report.json"; exit 1; }
rustc --edition 2021 -Dwarnings "$dest/rules/tests.rs" -o "$dest/rules/run"
("$dest/rules/run" --test-threads=4 2>&1 || true) | cat > "$dest/rules/log" # one writer
python3 - "$dest" <<'PYTHON'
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
if len(pest) != 46 or pest.keys() != rust.keys() or not total or int(total[1]) + int(total[2]) != len(rust) or int(total[2]) != len(failed):
    raise SystemExit(f"incomplete comparison: {len(pest)} in Pest, {len(rust)} translated\n{pest.keys() ^ rust.keys()}\n{log[-2000:]}")
wrong = [name for name, passed in pest.items() if passed != name.startswith("accepts")]
different = [name for name in pest if pest[name] != rust[name]]
if wrong or different:
    print((directory / "pest.log").read_text()[-6000:], log[-6000:], sep="\n")
    raise SystemExit(f"unexpected in Pest: {wrong}\ndifferent when translated: {different}")
print(f"Verified {len(pest)} cases of a page against Pest Browser")
PYTHON
