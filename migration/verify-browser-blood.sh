#!/usr/bin/env bash
# Run the same binary on Chrome and on Blood Browser, whose path is in LARAVEL_BROWSER_BLOOD: what has to fail
# fails on both, the output says which browser it was, and --retry-on-chrome gives Chrome's result.
# Nothing downloads that browser, so CI doesn't run this.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${LARAVEL_BROWSER_BLOOD:?has to be the path of Blood Browser}"
dest=$(mktemp -d)
prefix="browser_blood_$$"
cleanup() {
    rm -f -- "tests/$prefix"_*.rs "tests/$prefix"_*.rs.json
    rm -rf -- "$dest"
}
trap cleanup EXIT
printf 'name\nLamp' > "$dest/sample.csv"
chmod -R a+rX "$dest"
export LARAVEL_TEST_PAGES="$PWD/migration/fixtures/BrowserShopPage.php" CARGO_INCREMENTAL=0
# PHP formats one of the selectors.
export UNIT_BOOTSTRAP="$PWD/baseline/vendor/autoload.php"
python3 - "$dest" <<'PYTHON'
from pathlib import Path
import sys
dest = Path(sys.argv[1])
fixtures = Path('migration/fixtures')
setup = Path('baseline/tests/ParityTest.php').read_text().split("\nit(")[0]
page = (fixtures/'BrowserShop.js').read_text().replace('\\', '\\\\').replace("'", "\\'")
sources = {'works': ['BrowserShop', 'BrowserQuick'], 'fails': ['BrowserShopMistakes', 'BrowserQuickMistakes'], 'chrome': ['BrowserQuickOnChrome']}
for name, files in sources.items():
    cases = '\n'.join((fixtures/f'{file}.php').read_text().removeprefix('<?php\n').replace('use Tests\\Pages\\ShopPage;\n', '') for file in files)
    cases = 'use Tests\\Pages\\ShopPage;\n' + cases
    (dest/f'{name}Test.php').write_text(setup + '\n' + cases.replace('SHOP_PAGE', page).replace('SAMPLE_FILE', str(dest/'sample.csv')))
PYTHON
targets=()
for name in works fails chrome; do
    LARAVEL_TEST_BROWSER_ENGINE=direct php migration/migrate.php "$dest/${name}Test.php" "tests/${prefix}_$name.rs" > "$dest/log" 2>&1 ||
        { cat "$dest/log"; exit 1; }
    grep -Eq "^Browser engines: [0-9]+ tests on the direct engine, 0 on Playwright$" "$dest/log" || { cat "$dest/log"; exit 1; }
    targets+=(--test "${prefix}_$name")
done
cargo test --locked --no-run "${targets[@]}"

# run <browser> <name> <how it ends> <what the output says>
run() {
    local status=0
    LARAVEL_TEST_BROWSER=$1 cargo test --locked --test "${prefix}_$2" -- ::php > "$dest/log" 2>&1 || status=$?
    { grep -q "^test result: $3" "$dest/log" && grep -Eq "$4" "$dest/log"; } || { cat "$dest/log"; echo "$2 on $1: expected $3 and $4"; exit 1; }
}
blood='run on blood-browser [0-9.]+, not on Chrome'
fails=$(grep -c "^it(" "$dest/failsTest.php")
on_chrome=$(grep -c "^it(" "$dest/chromeTest.php")
for browser in chrome blood; do
    said=$([[ $browser == blood ]] && echo "$blood" || echo 'run on [A-Za-z]*Chrome/')
    run $browser works 'ok\.' "$said"
    run $browser fails "FAILED\. 0 passed; $fails failed" "$said"
done
run chrome chrome 'ok\.' 'run on [A-Za-z]*Chrome/'
run blood chrome "FAILED\. 0 passed; $on_chrome failed" 'run this test on Chrome'
test "$(grep -c 'run this test on Chrome' "$dest/log")" -ge "$on_chrome"

# What can't be chosen stops the tests.
run firefox works 'FAILED\. 0 passed' 'LARAVEL_TEST_BROWSER is chrome or blood, not "firefox"'
LARAVEL_BROWSER_BLOOD= run blood works 'FAILED\. 0 passed' 'needs the path of Blood Browser in LARAVEL_BROWSER_BLOOD'
LARAVEL_BROWSER_BLOOD=/bin/false run blood works 'FAILED\. 0 passed' "couldn't start Blood Browser at /bin/false"
LARAVEL_BROWSER_CHROME=$LARAVEL_BROWSER_BLOOD run chrome works 'FAILED\. 0 passed' 'ask for it with LARAVEL_TEST_BROWSER=blood'

printf '[testing]\nbackend = "php"\nworkers = 1\n[php]\npath = "php"\nrouter = "php/router.php"\n' > "$dest/config.toml"
runner() {
    LARAVEL_TEST_CONFIG="$dest/config.toml" LARAVEL_TEST_BROWSER=$1 cargo run --locked --quiet -- --suite "${prefix}_$2" --backend php "${@:3}" > "$dest/log" 2>&1
}
# A failed launch is a configuration error. Chrome must not turn it into a pass.
if LARAVEL_BROWSER_BLOOD=/bin/false runner blood works --retry-on-chrome; then
    cat "$dest/log"
    echo "Expected the Blood Browser launch to fail without a retry"
    exit 1
fi
grep -q "couldn't start Blood Browser at /bin/false" "$dest/log"
if grep -q '^Again on Chrome:' "$dest/log"; then cat "$dest/log"; exit 1; fi

runner blood chrome --retry-on-chrome || { cat "$dest/log"; exit 1; }
grep -q "^$on_chrome tests on Blood Browser, $on_chrome of them again on Chrome" "$dest/log" || { cat "$dest/log"; exit 1; }
if runner blood chrome; then echo "Expected the tests to fail without the retry"; exit 1; fi
if runner blood fails --retry-on-chrome; then echo "Expected Chrome to reject the mistakes too"; exit 1; fi
grep -q "^$fails tests on Blood Browser, $fails of them again on Chrome" "$dest/log" || { cat "$dest/log"; exit 1; }
if runner chrome chrome --retry-on-chrome; then echo "Expected the retry to need Blood Browser"; exit 1; fi
grep -q 'requires LARAVEL_TEST_BROWSER=blood' "$dest/log" || { cat "$dest/log"; exit 1; }
if runner firefox works; then echo "Expected the runner to reject another browser"; exit 1; fi
echo "Verified one binary on Chrome and on Blood Browser, $fails mistakes on both and the retry on Chrome"
