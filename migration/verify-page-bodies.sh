#!/usr/bin/env bash
# Browser tests that give their page to code of the project: methods, sign-ins, origins, closures. The same files run
# in Pest and in Rust, on Playwright and on the direct engine. What has to pass passes and what has to fail fails in
# all of them, and the manifest says which ones are Rust whole.
# Pest Browser has to be 5.3 or later, which remembers the errors of the documents before.
# With names, such as `verify-page-bodies.sh vendor/autoload.php Methods Origins`, only those files run.
set -euo pipefail
cd "$(dirname "$0")/.."
autoload=$(realpath "${1:?Supply the Composer autoload of a project with Laravel, Pest Browser, Mockery and Playwright}")
project=$(dirname "$(dirname "$autoload")")
fixtures="$PWD/migration/fixtures/bodies"
topics=("${@:2}")
if [[ ${#topics[@]} -eq 0 ]]; then
    for file in "$fixtures"/tests/Browser/*MistakesTest.php; do file=$(basename "$file"); topics+=("${file%MistakesTest.php}"); done
fi
dest=$(mktemp -d "$project/BodiesXXXXXX")
suite=$(basename "$dest")
prefix="page_bodies_$$"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$prefix"_*.rs "tests/$prefix"_*.json' EXIT
cp -R "$fixtures"/. "$dest"
mkdir -p "$dest"/{bootstrap/cache,config,resources/views,routes,public,storage/framework/{views,sessions,cache},driver}
ln -s "$(dirname "$autoload")" "$dest/vendor"
: > "$dest/.env"
cat > "$dest/boot.php" <<PHP
<?php
namespace Pest\Browser { if (!trait_exists(Browsable::class)) { trait Browsable {} } }
namespace {
function test(): object { return \$GLOBALS['case']; }
require '$autoload';
require '$dest/tests/bootstrap.php';
final class ExampleCase extends \Tests\BrowserCase {
    use \Pest\Browser\Browsable, \Tests\Concerns\OpensShop, \Tests\Concerns\TriesPages;
    // What the role adapter gets of a user.
    public function browserFixtureAddress(object \$user): string { return \$user->email; }
    public function scenario(): void {}
    public function start(): static { \$this->setUp(); return \$this; }
}
(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
\\PestRustUnit\\projectFunctions();
return \$GLOBALS['case'] = (new ExampleCase('scenario'))->start();
}
PHP
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
# The results are read from Pest's own text.
export PAO_DISABLE=1
export APP_ENV=testing PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0

pest() {
    (cd "$project" && vendor/bin/pest --test-directory="$suite/tests" "$suite/tests/Browser/$1Test.php" --colors=never --no-coverage)
}
agrees() {
    local fails
    fails=$(sed -n -e 's/^it(.*/1/p' -e 's/^\/\/ And \([0-9]*\) rows more\.$/\1/p' "$dest/tests/Browser/$1MistakesTest.php" | paste -sd+ - | bc)
    pest "$1" || return 1
    if pest "$1Mistakes" > "$dest/$1.fails" 2>&1; then echo "Expected Pest to reject the mistakes of $1"; return 1; fi
    grep -Eq "Tests: +$fails failed" "$dest/$1.fails" && ! grep -Eq "Tests:.*passed" "$dest/$1.fails" || { cat "$dest/$1.fails"; return 1; }
}
jobs=()
for topic in "${topics[@]}"; do agrees "$topic" > "$dest/$topic.log" 2>&1 & jobs+=($!); done
status=0
for i in "${!jobs[@]}"; do wait "${jobs[$i]}" || { cat "$dest/${topics[$i]}.log"; status=1; }; done
[[ $status = 0 ]] || exit 1
echo "Pest agrees"

# As `suite` does: the version of the plugin in this project says what a page remembers.
export LARAVEL_TEST_PARSER_AUTOLOAD="$autoload"
export LARAVEL_TEST_BROWSER_SERVER=case LARAVEL_TEST_BROWSER_HELPERS="$dest/tests/Pest.php" LARAVEL_TEST_PROJECT_NAMES="$dest/names.json"
export LARAVEL_TEST_BROWSER_ROLES="$dest/roles.rs" LARAVEL_TEST_ROLE_MODELS=before UNIT_BOOTSTRAP="$dest/boot.php" NODE_PATH="$PWD/baseline/node_modules"
# One program for each engine, whose files share their runtime. The first topic is also a program of its own, which has
# its runtime inside.
files=$(printf '%s\n' "${topics[@]}" | python3 -c 'import json, sys; print(json.dumps([f"tests/Browser/{topic}{kind}Test.php" for topic in sys.stdin.read().split() for kind in ["", "Mistakes"]]))')
targets=()
for engine in playwright direct; do
    LARAVEL_TEST_BROWSER_ENGINE=$engine php migration/batch.php "$dest/tests/Browser" "${prefix}_$engine" --combined "$dest" --only-files "$files" > "$dest/log" 2>&1 ||
        { cat "$dest/log"; exit 1; }
    LARAVEL_TEST_BROWSER_ENGINE=$engine php migration/migrate.php "$dest/tests/Browser/${topics[0]}Test.php" "tests/${prefix}_alone_$engine.rs" > "$dest/log" 2>&1 ||
        { cat "$dest/log"; exit 1; }
    targets+=(--test "${prefix}_$engine" --test "${prefix}_alone_$engine")
done
# Which ones Rust has whole. The comment "stays in PHP" of a fixture marks the others.
python3 - "$dest" "$prefix" "${topics[@]}" <<'PYTHON'
import json, os, re, sys
from pathlib import Path
dest, prefix, topics = sys.argv[1], sys.argv[2], sys.argv[3:]
whole = total = 0
problems = []
rows = {engine: json.loads(Path("tests", f"{prefix}_{engine}.rs.json").read_text())["cases"] for engine in ["playwright", "direct"]}
for topic in topics:
    for kind in ["", "Mistakes"]:
        source = Path(dest, "tests/Browser", f"{topic}{kind}Test.php").read_text()
        kept = {"it " + name for name in re.findall(r"^// Stays in PHP.*\nit\('((?:[^'\\]|\\.)*)'", source, re.M)}
        # What the direct engine does not have.
        only = {"it " + name for name in re.findall(r"^// On Playwright only.*\nit\('((?:[^'\\]|\\.)*)'", source, re.M)}
        for engine in ["playwright", "direct"]:
            for case in rows[engine]:
                if case["file"] != f"tests/Browser/{topic}{kind}Test.php":
                    continue
                is_kept = case.get("page") == "php"
                if is_kept != (case["pest_name"] in kept):
                    problems.append(f"{topic}{kind}, {engine}: {case['pest_name']}: {case.get('page_reason', 'Rust has it whole')}")
                if not is_kept and engine == "direct" and case.get("engine") != "direct" and case.get("engine_reason") != "a second tab" and case["pest_name"] not in only:
                    problems.append(f"{topic}{kind}: {case['pest_name']} is not on the direct engine: {case.get('engine_reason')}")
                if engine == "direct":
                    total += 1
                    whole += not is_kept
if problems:
    raise SystemExit("\n".join(problems))
print(f"{whole} of {total} tests are Rust whole")
PYTHON
cargo test --locked --no-run --message-format=json-render-diagnostics "${targets[@]}" > "$dest/built" 2> "$dest/log" || { cat "$dest/log"; exit 1; }
python3 - "$dest" "$prefix" "${topics[@]}" <<'PYTHON'
import hashlib, json, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
dest, prefix, topics = sys.argv[1], sys.argv[2], sys.argv[3:]
programs = {}
for line in Path(dest, "built").read_text().splitlines():
    row = json.loads(line)
    if row.get("executable") and row["target"]["name"].startswith(prefix):
        programs[row["target"]["name"]] = row["executable"]

def problem(job):
    topic, kind, engine = job
    file = f"tests/Browser/{topic}{kind}Test.php"
    source = Path(dest, file).read_text()
    count = len(re.findall(r"^it\(", source, re.M)) + sum(map(int, re.findall(r"^// And (\d+) rows more\.$", source, re.M)))
    name = f"{topic}{kind}, {engine}"
    command = [programs[f"{prefix}_{engine}"], f"file_{hashlib.sha256(file.encode()).hexdigest()[:16]}::"]
    if engine.startswith("alone"):
        command = [programs[f"{prefix}_{engine}"]]
    run = subprocess.run([*command, "--test-threads=2"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", timeout=300)
    wanted = f"0 passed; {count} failed" if kind else f"{count} passed; 0 failed"
    # A mistake has to fail as a test, and not because its own machinery stopped.
    broken = re.findall(r"translate again|Uncaught|unknown page|threw Error|\(Error\)|\(TypeError\)", run.stdout)
    if wanted not in run.stdout or broken:
        return f"== {name}: expected {wanted} {broken}\n{run.stdout}"

jobs = [(topic, kind, engine) for topic in topics for kind in ["", "Mistakes"] for engine in ["playwright", "direct"]]
jobs += [(topics[0], "", engine) for engine in ["alone_playwright", "alone_direct"]]
with ThreadPoolExecutor(3) as pool:
    problems = [found for found in pool.map(problem, jobs) if found]
if problems:
    raise SystemExit("\n".join(problems))
PYTHON
echo "Verified ${topics[*]} in Pest, on Playwright and on the direct engine"
