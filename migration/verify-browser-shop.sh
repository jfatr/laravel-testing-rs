#!/usr/bin/env bash
# Run the same page objects in Pest, on Playwright and on the direct engine: helpers of a base class that
# build selectors, labels, :has() and uploads. What has to fail fails on the three.
set -euo pipefail
cd "$(dirname "$0")/.."
export PAO_DISABLE=1  # with laravel/pao, Pest writes JSON when an agent runs it
dest=$(mktemp -d "$PWD/baseline/ShopXXXXXX")
suite=$(basename "$dest")
targets=()
for name in works fails; do
    for engine in playwright direct; do targets+=("browser_shop_${name}_${engine}_$$"); done
done
targets+=("browser_shop_late_direct_$$" "browser_shop_late_asked_$$")
cleanup() {
    for target in "${targets[@]}"; do rm -f -- "tests/$target.rs" "tests/$target.rs.json"; done
    rm -rf -- "$dest"
}
trap cleanup EXIT
printf 'name\nLamp' > "$dest/sample.csv"
export LARAVEL_TEST_PAGES="$PWD/migration/fixtures/BrowserShopPage.php"
# PHP formats one of the selectors.
export UNIT_BOOTSTRAP="$PWD/baseline/vendor/autoload.php"
python3 - "$dest" <<'PYTHON'
from pathlib import Path
import sys
dest = Path(sys.argv[1])
fixtures = Path('migration/fixtures')
setup = Path('baseline/tests/ParityTest.php').read_text().split("\nit(")[0]
page = (fixtures/'BrowserShop.js').read_text().replace('\\', '\\\\').replace("'", "\\'")
for name, source in [('Works', 'BrowserShop.php'), ('Fails', 'BrowserShopMistakes.php')]:
    cases = (fixtures/source).read_text().removeprefix('<?php\n')
    if name == 'Fails':
        cases = 'use Tests\\Pages\\ShopPage;\n' + cases
    (dest/f'{name}Test.php').write_text(setup + '\n' + cases.replace('SHOP_PAGE', page).replace('SAMPLE_FILE', str(dest/'sample.csv')))
PYTHON
pest() {
    (cd baseline && php -d auto_prepend_file="$LARAVEL_TEST_PAGES" "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" \
        "$suite/$1Test.php" --colors=never --no-coverage)
}
works=$(grep -c "^it(" "$dest/WorksTest.php")
fails=$(grep -c "^it(" "$dest/FailsTest.php")
pest Works
if pest Fails > "$dest/log"; then echo "Expected Pest to reject the mistakes"; exit 1; fi
grep -Eq "Tests: +$fails failed \(" "$dest/log" || { cat "$dest/log"; exit 1; }
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0
at=0
for name in Works Fails; do
    for engine in playwright direct; do
        LARAVEL_TEST_BROWSER_ENGINE=$engine php migration/migrate.php "$dest/${name}Test.php" "tests/${targets[$at]}.rs" > "$dest/log" 2>&1 ||
            { cat "$dest/log"; exit 1; }
        # Every one of them is for the direct engine.
        if [[ "$engine" == direct ]]; then grep -Eq "^Browser engines: [0-9]+ tests on the direct engine, 0 on Playwright$" "$dest/log"; fi
        at=$((at + 1))
    done
done
cargo test --locked --no-run --test "${targets[0]}" --test "${targets[1]}" --test "${targets[2]}" --test "${targets[3]}"
cargo test --locked --test "${targets[0]}" --test "${targets[1]}"
if cargo test --locked --no-fail-fast --test "${targets[2]}" --test "${targets[3]}" > "$dest/log" 2>&1; then
    echo "Expected both engines to reject the mistakes"
    exit 1
fi
# Each case runs on two applications.
test "$(grep -c "^test result: FAILED. 0 passed; $((2 * fails)) failed" "$dest/log")" -eq 2 || { cat "$dest/log"; exit 1; }
# A selector that Playwright takes and the direct engine doesn't, known only as the test runs. The test fails and
# says how to give it back to Playwright, where it passes. The tests around it stay where they were.
cat > "$dest/LateTest.php" <<'PHP'
<?php
it('looks for what is near', function () {
    $page = visit('/');
    $page->script('document.body.innerHTML = "<b id=one>One</b><i>Two</i>"; true');
    // A place for a comment.
    $page->assertVisible($page->script('"i:near(#one)"'));
});

it('looks for one', function () {
    $page = visit('/');
    $page->assertVisible($page->script('"button >> nth=0"'));
});
PHP
export LARAVEL_TEST_BROWSER_ENGINE=direct
php migration/migrate.php "$dest/LateTest.php" "tests/${targets[4]}.rs" > "$dest/log" 2>&1 || { cat "$dest/log"; exit 1; }
grep -q "^Browser engines: 2 tests on the direct engine, 0 on Playwright$" "$dest/log"
sed -i.bak 's|// A place for a comment.|// browser-engine: playwright|' "$dest/LateTest.php"
php migration/migrate.php "$dest/LateTest.php" "tests/${targets[5]}.rs" > "$dest/log" 2>&1 || { cat "$dest/log"; exit 1; }
grep -q "1 on Playwright: a comment of the test" "$dest/log"
unset LARAVEL_TEST_BROWSER_ENGINE
if cargo test --locked --test "${targets[4]}" > "$dest/log" 2>&1; then echo "Expected the direct engine to refuse a selector"; exit 1; fi
grep -q "^test result: FAILED. 2 passed; 2 failed" "$dest/log" || { cat "$dest/log"; exit 1; }
grep -Fq "the direct engine didn't run this step: the test built the selector \"i:near(#one)\", and from \"near(#one)\" on it isn't one" "$dest/log" || { cat "$dest/log"; exit 1; }
grep -Fq 'put the comment `// browser-engine: playwright` in this test and translate it again' "$dest/log"
cargo test --locked --test "${targets[5]}"
echo "Verified $works page objects and $fails mistakes in Pest, on Playwright and on the direct engine"
