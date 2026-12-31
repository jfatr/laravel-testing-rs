#!/usr/bin/env bash
# Run identical page interactions in Pest and both translated applications.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d "$PWD/baseline/PageXXXXXX")
suite=$(basename "$dest")
target="browser_webpage_$$"
out="tests/$target.rs"
test ! -e "$out" && test ! -e "$out.json"
server=
cleanup() {
    if [[ -n "$server" ]]; then kill "$server" 2>/dev/null || true; fi
    for generated in "$out" "$out.json"; do
        if test -f "$generated"; then unlink "$generated"; fi
    done
    python3 -c 'import shutil, sys; shutil.rmtree(sys.argv[1])' "$dest"
}
trap cleanup EXIT
export LARAVEL_TEST_PAGES="$PWD/migration/fixtures/BrowserPanel.php"
# Later classes are parser fixtures with intentionally incompatible overrides.
sed '/^final class ServicedPanel/,$d' "$LARAVEL_TEST_PAGES" > "$dest/Panel.php"
node -e '
const server = require("node:http").createServer((req, res) => {
    setTimeout(() => res.end(), req.url === "/3" ? 3000 : 12000)
})
server.listen(0,"127.0.0.1",()=>console.log("http://127.0.0.1:"+server.address().port))
' > "$dest/url" &
server=$!
for i in {1..100}; do if [[ -s "$dest/url" ]]; then break; fi; sleep .05; done
test -s "$dest/url"
sed '/^it(/,$d' baseline/tests/ParityTest.php > "$dest/WebpageTest.php"
sed "1d;s|IMAGE_SERVER|$(cat "$dest/url")|g" migration/fixtures/BrowserWebpage.php >> "$dest/WebpageTest.php"
# A group check must catch a selected second radio even when the first is clear.
sed -e 's/name="side" value="L"/name="side" value="L" checked/' -e "/maybeVisible(.*0.1)/s/toBeTrue/toBeFalse/" "$dest/WebpageTest.php" > "$dest/SelectedTest.php"
cat >> "$dest/SelectedTest.php" <<'PHP'
it('rejects a frozen visible toast', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script(<<<'JS'
        (() => {
            document.body.innerHTML = '<p id="toast">Saved</p>';
            setTimeout(() => {
                const end = performance.now() + 6000;
                while (performance.now() < end) {}
            }, 0);
            return true;
        })()
        JS);
    expect($panel->maybeVisible('#toast', 0.1))->toBeFalse();
});

it('rejects a late enabled probe', function () {
    $screen = visit($this->base.'/');
    $panel = new \Tests\Pages\BrowserPanel($screen);
    $screen->script('setTimeout(() => document.body.insertAdjacentHTML("beforeend", "<button id=late>Ready</button>"), 7000); true');
    $panel->waitUntilEnabled('#late', 10.0);
    $screen->assertEnabled('#late');
});
PHP
# Reuse the same delayed toast. Raw reads must not wait for it to appear.
for method in isVisible count; do
    expected='toBeTrue()'
    if [[ "$method" == count ]]; then expected='toBe(1)'; fi
    sed -n "/^it('accepts absence before a toast/,/^});/p" "$dest/WebpageTest.php" |
        sed -e "s/accepts absence before a toast appears during loading/rejects early $method/" \
            -e "s/.*assertDontSee.*/    expect(\$screen->page()->locator('#toast')->$method())->$expected;/" >> "$dest/SelectedTest.php"
done
(
    cd baseline
    if php -d auto_prepend_file="$dest/Panel.php" "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/SelectedTest.php" --colors=never --no-coverage --filter='reads fields|short probe|frozen visible|late enabled|rejects early' >"$dest/negative-pest" 2>&1; then
        echo "Expected Pest to reject the second selected radio"
        exit 1
    fi
    grep -Fq "6 failed" "$dest/negative-pest"
    grep -Fq "Failed asserting that false is true" "$dest/negative-pest"
    grep -Fq "Failed asserting that 0 is identical to 1" "$dest/negative-pest"
    test "$(grep -c 'Timeout 5000ms exceeded' "$dest/negative-pest")" -eq 2
    grep -Fq 'Expected no radio buttons in group [side]' "$dest/negative-pest"
    grep -Fq "Failed asserting that true is false" "$dest/negative-pest"
)
(
    cd baseline
    php -d auto_prepend_file="$dest/Panel.php" "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/WebpageTest.php" --colors=never --no-coverage --log-junit "$dest/reference.xml"
)
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export CARGO_INCREMENTAL=0
php migration/migrate.php "$dest/WebpageTest.php" "$out"
# The counts go to stderr: a line that cargo prints to stdout at the same time would cut one of them in two.
UNIT_REPORT_CHECKS=1 cargo test --locked --test "$target" -- --nocapture 2>"$dest/checks" || { cat "$dest/checks"; exit 1; }
python3 - "$dest" "$out.json" <<'PYTHON'
import json
from pathlib import Path
import re
import sys
import xml.etree.ElementTree as ET

directory = Path(sys.argv[1])
cases = json.loads(Path(sys.argv[2]).read_text())["cases"]
reference = ET.parse(directory / "reference.xml").findall(".//testcase")
counts = re.findall(r"case_(\d+): (\d+) checks", (directory / "checks").read_text())
if len(reference) != 19 or len(cases) != len(reference) or len(counts) != 2 * len(cases):
    raise RuntimeError("Incomplete Webpage comparison")
for i, (case, expected) in enumerate(zip(cases, reference)):
    actual = [n for index, n in counts if int(index) == i]
    if case["pest_name"] != expected.get("name") or actual != [expected.get("assertions")] * 2:
        raise RuntimeError((case["pest_name"], expected.attrib, actual))
print("Verified Webpage assertions against Pest in both translated applications")
PYTHON
mv "$out" "$dest/positive.rs"
mv "$out.json" "$dest/positive.rs.json"
php migration/migrate.php "$dest/SelectedTest.php" "$out"
if cargo test --locked --test "$target" -- pest_1_reads_fields finishes_a_short_probe rejects_a_frozen rejects_a_late rejects_early >"$dest/negative" 2>&1; then
    echo "Expected the translated negative controls to fail"
    exit 1
fi
trap 'cat "$dest/negative"' ERR
test "$(grep -c 'radio group has a selection' "$dest/negative")" -eq 2
test "$(grep -c 'browser read exceeded 5000 ms' "$dest/negative")" -eq 4
test "$(grep -c 'toBeTrue at PHP line' "$dest/negative")" -eq 2
test "$(grep -c 'toBe at PHP line' "$dest/negative")" -eq 2
grep -Fq '0 passed; 12 failed' "$dest/negative"
echo "Verified radio selection, visible and frozen toasts a late enabled probe and two early reads fail in Pest and both translations"
