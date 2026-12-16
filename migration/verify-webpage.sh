#!/usr/bin/env bash
# Run identical page interactions in Pest and both translated applications.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d "$PWD/baseline/PageXXXXXX")
suite=$(basename "$dest")
target="browser_webpage_$$"
out="tests/$target.rs"
test ! -e "$out" && test ! -e "$out.json"
cleanup() {
    for generated in "$out" "$out.json"; do
        if test -f "$generated"; then unlink "$generated"; fi
    done
    python3 -c 'import shutil, sys; shutil.rmtree(sys.argv[1])' "$dest"
}
trap cleanup EXIT
sed '/^it(/,$d' baseline/tests/ParityTest.php > "$dest/WebpageTest.php"
tail -n +2 migration/fixtures/BrowserWebpage.php >> "$dest/WebpageTest.php"
(
    cd baseline
    php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/WebpageTest.php" --colors=never --no-coverage --log-junit "$dest/reference.xml"
)
mkdir "$dest/driver"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export CARGO_INCREMENTAL=0
php migration/migrate.php "$dest/WebpageTest.php" "$out"
UNIT_REPORT_CHECKS=1 cargo test --locked --test "$target" -- --nocapture 2>&1 | tee "$dest/checks"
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
if len(reference) != 3 or len(cases) != len(reference) or len(counts) != 2 * len(cases):
    raise RuntimeError("Incomplete Webpage comparison")
for i, (case, expected) in enumerate(zip(cases, reference)):
    actual = [n for index, n in counts if int(index) == i]
    if case["pest_name"] != expected.get("name") or actual != [expected.get("assertions")] * 2:
        raise RuntimeError((case["pest_name"], expected.attrib, actual))
print("Verified Webpage assertions against Pest in both translated applications")
PYTHON
# A group check must catch a selected second radio even when the first is clear.
sed 's/name="side" value="L"/name="side" value="L" checked/' "$dest/WebpageTest.php" > "$dest/SelectedTest.php"
(
    cd baseline
    if php "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/SelectedTest.php" --colors=never --no-coverage --filter='reads fields' >"$dest/negative-pest" 2>&1; then
        echo "Expected Pest to reject the second selected radio"
        exit 1
    fi
    grep -Fq 'Expected no radio buttons in group [side]' "$dest/negative-pest"
)
mv "$out" "$dest/positive.rs"
mv "$out.json" "$dest/positive.rs.json"
php migration/migrate.php "$dest/SelectedTest.php" "$out"
if cargo test --locked --test "$target" -- pest_1_reads_fields >"$dest/negative" 2>&1; then
    echo "Expected both translated tests to reject the second selected radio"
    exit 1
fi
test "$(grep -c 'radio group has a selection' "$dest/negative")" -eq 2
grep -Fq '0 passed; 2 failed' "$dest/negative"
echo "Verified a selected second radio fails in Pest and both translated applications"
