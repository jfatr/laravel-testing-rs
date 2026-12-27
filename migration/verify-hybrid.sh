#!/usr/bin/env bash
# Use a dedicated test-only Pest installation. Run only the synthetic examples.
set -euo pipefail
cd "$(dirname "$0")/.."
project=$(cd "${1:?Pass a disposable Pest project}" && pwd)
pest="$project/vendor/bin/pest"
if [[ ! -f "$pest" ]]; then pest="$project/bin/pest"; fi
test -f "$pest"
dest=$(mktemp -d)
testfile=$(mktemp -d "$project/tests/BridgeXXXXXXXX")
trap 'rm -rf -- "$dest" "$testfile"' EXIT
mkdir "$dest/input"
cp migration/fixtures/Hybrid.php "$dest/input/ExampleTest.php"
file="$testfile/ExampleTest.php"
cp "$dest/input/ExampleTest.php" "$file"
run_pest() {
    (cd "$project"; php "$@" "$pest" "$file" --no-coverage --colors=never --log-junit "$dest/report.xml")
}
run_pest
cp "$dest/report.xml" "$dest/base.xml"
php migration/hybrid.php "$dest/input" "$dest/output"
rustc --edition 2021 -D warnings --test "$dest/output/steps.rs" -o "$dest/verify"
"$dest/verify"
rustc --edition 2021 -D warnings "$dest/output/steps.rs" -o "$dest/output/steps"
cp "$dest/output/tests/ExampleTest.php" "$file"
run_pest -d "auto_prepend_file=$dest/output/bridge.php"
php -r '
function cases($p) {
    $out = [];
    foreach (simplexml_load_file($p)->xpath("//testcase") as $case) {
        $out[] = [(string) $case["name"], (int)$case["assertions"]];
        if (isset($case->failure) || isset($case->error) || isset($case->skipped)) exit(2);
    }
    return $out;
}
$a = cases($argv[1]);
if (count($a) !== 8 || $a !== cases($argv[2])) exit(1);
' "$dest/base.xml" "$dest/report.xml"
sed "s/'toBe', false, 4)/'toBe', false, 5)/" "$dest/output/tests/ExampleTest.php" > "$file"
if run_pest -d "auto_prepend_file=$dest/output/bridge.php" > "$dest/negative.log"; then exit 1; fi
php -r '
$r = simplexml_load_file($argv[1]);
$failures = $r->xpath("//testcase/failure");
if (count($failures) !== 1 || !str_contains((string)$failures[0],"Rust toBe failed") ||
    count($r->xpath("//testcase")) !== 8 || $r->xpath("//error")) exit(1);
' "$dest/report.xml"
echo "Matched Pest and detected the intentional mismatch."
