#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
server=
trap 'if [[ -n "$server" ]]; then kill "$server" 2>/dev/null || true; fi; rm -rf -- "$dest"' EXIT
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
node -e 'require("playwright")'
cat > "$dest/server.cjs" <<'JS'
const server=require('node:http').createServer((req,res)=>{
    res.setHeader('content-type','text/html')
    res.end('<input id="name"><button onclick="document.querySelector(\'output\').textContent=document.querySelector(\'input\').value">Send</button><output></output>')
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
            $page->click('button');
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
