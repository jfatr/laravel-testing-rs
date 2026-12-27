#!/usr/bin/env bash
# Compare against Pest-generated references, then deliberately substitute
# one equally sized screenshot and check both the failure and the diff.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d "$PWD/baseline/ShotXXXXXX")
suite=$(basename "$dest")
target="browser_snapshots_$$"
out="tests/$target.rs"
test ! -e "$out" && test ! -e "$out.json"
cleanup() {
    for generated in "$out" "$out.json"; do
        if test -f "$generated"; then unlink "$generated"; fi
    done
    python3 -c 'import shutil, sys; shutil.rmtree(sys.argv[1])' "$dest"
}
trap cleanup EXIT
sed '/^it(/,$d' baseline/tests/ParityTest.php > "$dest/ScreenTest.php"
cat >> "$dest/ScreenTest.php" <<'PHP'
it('compares a_page!',function(){
    $screen = visit($this->base.'/');
    $screen->resize(320,200);
    $screen->script('document.body.style.cssText="margin:0;height:360px;background:#224466"; document.body.replaceChildren();true');
    $screen->assertScreenshotMatches()->assertScreenshotMatches(openDiff:false,fullPage:false);
});
test('compare variant',function(string $color){
    $screen = visit($this->base.'/');
    $screen->resize(320,200);
    $screen->script('document.body.style.cssText="margin:0;height:360px;background:#226644"; document.body.replaceChildren();true');
    $screen->assertScreenshotMatches(false);
})->with(['first_case'=>['blue']]);
PHP
(
    cd baseline
    php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/ScreenTest.php" --colors=never --no-coverage --update-snapshots
    php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/ScreenTest.php" --colors=never --no-coverage
)
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export PEST_SNAPSHOTS_DIR="$dest/.pest/snapshots" PEST_SCREENSHOTS_DIR="$dest/captures"
export PEST_UPDATE_SNAPSHOTS=0 PEST_OPEN_DIFF=0 CI=1 CARGO_INCREMENTAL=0
php migration/migrate.php "$dest/ScreenTest.php" "$out"
cargo test --locked --test "$target"
refs="$PEST_SNAPSHOTS_DIR/ScreenTest"
wrong="$refs/compare_variant_with_data_set__dataset__first__case__.snap"
second="$refs/it_compares_a__page___2.snap"
test -s "$refs/it_compares_a__page_.snap"
test -s "$second" && test -s "$wrong"
test ! -e "$PEST_SCREENSHOTS_DIR/ImageDiffView"
cp "$wrong" "$second"
if cargo test --locked --test "$target" -- pest_1_compares_a_page::php --exact >"$dest/mismatch.log" 2>&1; then
    echo "Expected the second screenshot to fail"
    exit 1
fi
grep -Fq 'Screenshot does not match ScreenTest/it_compares_a__page___2.snap' "$dest/mismatch.log"
cmp "$wrong" "$second"
node - "$PEST_SCREENSHOTS_DIR/ImageDiffView" <<'JS'
const { chromium } = require('./baseline/node_modules/playwright-core');
const fs = require('node:fs');
const { pathToFileURL } = require('node:url');
(async () => {
    const dir = process.argv[2];
    const files = fs.readdirSync(dir);
    if (files.length !== 1) throw Error('Expected exactly one comparison');
    const browser = await chromium.launch();
    try {
        const page = await browser.newPage();
        await page.goto(pathToFileURL(dir + '/' + files[0]).href);
        await page.waitForFunction(() => document.querySelector('#summary').textContent.includes('changed pixels in pink'), {}, {timeout: 5000});
        const changed = await page.evaluate(() => {
            const canvas = document.querySelector('canvas');
            const pixel = canvas.getContext('2d').getImageData(0,0,1,1).data;
            return canvas.width === 320 && canvas.height === 200 && pixel.join(',') === '238,30,106,255';
        });
        if (!changed) throw Error('Expected a visible pixel difference');
    } finally { await browser.close(); }
})().catch(error => { console.error(error.message); process.exitCode = 1; });
JS
echo "Verified Pest screenshot parity, dataset names, capture order and a visual mismatch in Chromium"
