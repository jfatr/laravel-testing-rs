#!/usr/bin/env bash
# Tests that sign in as roles through a project's role adapter, in Pest, on Playwright and on the direct
# engine: what has to fail fails on the three, and each operation of an adapter gives the same on both engines.
# With a Composer autoload that has Laravel and Mockery it also signs in on the server of each case.
set -euo pipefail
cd "$(dirname "$0")/.."
export PAO_DISABLE=1  # with laravel/pao, Pest writes JSON when an agent runs it
autoload=${1:+$(realpath "$1")}
fixtures="$PWD/migration/fixtures/roles"
dest=$(mktemp -d "$PWD/baseline/RolesXXXXXX")
suite=$(basename "$dest")
prefix="browser_roles_$$"
server=
served=
cleanup() {
    if [[ -n "$server" ]]; then pkill -P "$server" 2>/dev/null || true; kill "$server" 2>/dev/null || true; fi
    rm -f -- "tests/$prefix"_*.rs "tests/$prefix"_*.rs.json
    rm -rf -- "$dest" ${served:+"$served"}
}
trap cleanup EXIT
mkdir "$dest/data" "$dest/driver" "$dest/adapter"
cp "$fixtures"/*.rs "$dest/adapter"
ln -s "$(command -v node)" "$dest/driver/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/driver/package"
export PLAYWRIGHT_DRIVER_PATH="$dest/driver" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0
export LARAVEL_TEST_PROJECT_NAMES="$fixtures/names.json" ROLES_DATA="$dest/data"
port=$(python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])')
# The test and the frontend share one server, which every case can use at once.
export PHP_BASE_URL="http://127.0.0.1:$port" PEST_FRONTEND_URL="http://127.0.0.1:$port"
PHP_CLI_SERVER_WORKERS=6 php -S "127.0.0.1:$port" "$fixtures/site.php" > "$dest/site.log" 2>&1 &
server=$!
for _ in $(seq 100); do curl -sf "$PHP_BASE_URL/open" > /dev/null && break; sleep 0.05; done

for name in BrowserRoles BrowserRolesMistakes; do
    { echo "<?php require_once '$fixtures/RolesCase.php'; uses(RolesCase::class);"; tail -n +2 "$fixtures/$name.php"; } > "$dest/${name}Test.php"
done
pest() {
    (cd baseline && "${PEST_BIN:-vendor/bin/pest}" --test-directory="$suite" "$suite/$1Test.php" --colors=never --no-coverage)
}
works=$(grep -c "^it(" "$fixtures/BrowserRoles.php")
fails=$(grep -c "^it(" "$fixtures/BrowserRolesMistakes.php")
pest BrowserRoles
if pest BrowserRolesMistakes > "$dest/log"; then echo "Expected Pest to reject the mistakes"; exit 1; fi
grep -Eq "Tests: +$fails failed \(" "$dest/log" || { cat "$dest/log"; exit 1; }

# translate <name> <engine> <adapter> <PHP file> <what the translator says>
translate() {
    LARAVEL_TEST_BROWSER_ENGINE=$2 LARAVEL_TEST_BROWSER_ROLES="$dest/adapter/$3.rs" php migration/migrate.php "$4" "tests/${prefix}_$1_$2.rs" > "$dest/log" 2>&1 ||
        { cat "$dest/log"; exit 1; }
    if [[ "$2" == direct ]]; then grep -Fq "$5" "$dest/log" || { cat "$dest/log"; echo "missing: $5"; exit 1; }; fi
}
cat > "$dest/Operations.php" <<'PHP'
<?php
it('runs every operation',function(){
    $screen=visit($this->frontendUrl('/open'));
    $this->browsingAsMember($screen);
    $screen->assertDontSee('Nothing says this');
});
PHP
# An adapter that asks for something of Playwright, and says so to its tests.
sed 's|^    Ok(page.url().ends_with("/panel"))|    let _ = page.playwright().is_closed();\n&|' "$fixtures/panel.rs" > "$dest/adapter/panel.rs"
! cmp -s "$fixtures/panel.rs" "$dest/adapter/panel.rs"
translate only direct browser_roles "$fixtures/BrowserRoles.php" "$works on Playwright: the role adapter uses playwright().is_closed"
cp "$fixtures/panel.rs" "$dest/adapter/panel.rs"
for engine in playwright direct; do
    translate works $engine browser_roles "$fixtures/BrowserRoles.php" "Browser engines: $works tests on the direct engine, 0 on Playwright"
    translate fails $engine browser_roles "$fixtures/BrowserRolesMistakes.php" "Browser engines: $fails tests on the direct engine, 0 on Playwright"
    translate shapes $engine shapes "$dest/Operations.php" "Browser engines: 1 tests on the direct engine, 0 on Playwright"
    translate operations $engine operations "$dest/Operations.php" "Browser engines: 1 tests on the direct engine, 0 on Playwright"
done
run() {
    LARAVEL_TEST_BROWSER_ROLES="$dest/adapter/$1.rs" cargo test --locked --no-fail-fast "${@:2}"
}
# Every shape compiles on both.
run shapes --test "${prefix}_shapes_playwright" --test "${prefix}_shapes_direct" --no-run
run operations --test "${prefix}_operations_playwright" --test "${prefix}_operations_direct" --no-run
for engine in playwright direct; do
    ROLES_NOTES="$dest/notes.$engine" run operations --test "${prefix}_operations_$engine" -- ::php
done
# Each engine can start a Chromium of another version, which the browser says in each request.
for engine in playwright direct; do sed 's|HeadlessChrome[^ ]*|HeadlessChrome|g' "$dest/notes.$engine" > "$dest/same.$engine"; done
diff "$dest/same.playwright" "$dest/same.direct"
run browser_roles --test "${prefix}_works_playwright" --test "${prefix}_works_direct" --test "${prefix}_only_direct" -- ::php
if run browser_roles --test "${prefix}_fails_playwright" --test "${prefix}_fails_direct" -- ::php > "$dest/log" 2>&1; then
    echo "Expected both engines to reject the mistakes"
    exit 1
fi
test "$(grep -c "^test result: FAILED. 0 passed; $fails failed" "$dest/log")" -eq 2 || { cat "$dest/log"; exit 1; }
# The two engines give the same words when the adapter refuses a role.
for reason in 'the session is of another case' 'expected the role editor, and the panel says member' 'These credentials do not match' 'no role for browsingAsAuditor'; do
    test "$(grep -c "browser role sign-in: \"$reason\"" "$dest/log")" -eq 2 || { cat "$dest/log"; echo "missing twice: $reason"; exit 1; }
done
# What the direct engine compiles is a copy, so a change in a file of the adapter needs a new translation.
echo '// Changed.' >> "$dest/adapter/panel.rs"
if run browser_roles --test "${prefix}_works_direct" --no-run > "$dest/log" 2>&1; then echo "Expected the build to ask for a translation"; exit 1; fi
grep -q 'the role adapter changed after the translation: translate again' "$dest/log" || { cat "$dest/log"; exit 1; }
echo "Verified $works sign-ins and $fails mistakes in Pest, on Playwright and on the direct engine"
if [[ -z "$autoload" ]]; then exit; fi

# The case server: each case serves its own application, and signs in there with the users that it made.
unset PHP_BASE_URL
export ROLES_APP="$dest/app" APP_ENV=testing LARAVEL_TEST_ROLE_MODELS=before LARAVEL_TEST_BROWSER_SERVER=case UNIT_BOOTSTRAP="$dest/boot.php"
mkdir -p "$dest/app"/{app,bootstrap/cache,config,resources/views,routes,public,storage/framework/{views,sessions,cache},tests}
ln -s "$(dirname "$autoload")" "$dest/app/vendor"
: > "$dest/app/.env"
echo '{"autoload":{"psr-4":{"App\\":"app/"}}}' > "$dest/app/composer.json"
cat > "$dest/boot.php" <<PHP
<?php
require '$autoload';
require_once '$fixtures/ServedCase.php';
final class ExampleCase extends ServedCase {
    public function scenario(): void {}
    public function start(): static { \$this->setUp(); return \$this; }
}
(new \PHPUnit\TextUI\Configuration\Builder)->build(['phpunit','--no-configuration']);
return (new ExampleCase('scenario'))->start();
PHP
for name in ServedRoles ServedRolesMistakes; do cp "$fixtures/$name.php" "$dest/app/tests/${name}Test.php"; done
works=$(grep -c "^it(" "$fixtures/ServedRoles.php")
fails=$(grep -c "^it(" "$fixtures/ServedRolesMistakes.php")
project=$(dirname "$(dirname "$autoload")")
if [[ -x "$project/vendor/bin/pest" && -d "$project/node_modules/playwright" ]]; then
    # Pest takes the folder of its vendor for the project.
    served=$(mktemp -d "$project/RolesXXXXXX")
    cp "$dest/app/tests"/*.php "$served"
    echo "<?php require_once '$fixtures/ServedPest.php'; pest()->extend(ServedPest::class)->in(__DIR__);" > "$served/Pest.php"
    served() {
        (cd "$project" && vendor/bin/pest --test-directory="$(basename "$served")" "$(basename "$served")/$1Test.php" --colors=never --no-coverage)
    }
    served ServedRoles
    if served ServedRolesMistakes > "$dest/log"; then echo "Expected Pest to reject the mistakes"; exit 1; fi
    grep -Eq "Tests: +$fails failed" "$dest/log" || { cat "$dest/log"; exit 1; }
else
    echo "No Pest with Playwright beside that vendor folder, so only the two engines are compared"
fi
for engine in playwright direct; do
    translate served $engine served_roles "$dest/app/tests/ServedRolesTest.php" "Browser engines: $works tests on the direct engine, 0 on Playwright"
    translate refused $engine served_roles "$dest/app/tests/ServedRolesMistakesTest.php" "Browser engines: $fails tests on the direct engine, 0 on Playwright"
done
run served_roles --test "${prefix}_served_playwright" --test "${prefix}_served_direct"
for engine in playwright direct; do
    # Its cases take the session of one of the same run.
    rm -f "$dest/data/session of a case"
    if run served_roles --test "${prefix}_refused_$engine" -- --test-threads=2 > "$dest/log" 2>&1; then echo "Expected $engine to reject the mistakes"; exit 1; fi
    grep -q "^test result: FAILED. 0 passed; $fails failed" "$dest/log" || { cat "$dest/log"; exit 1; }
    for user in stranger nobody; do
        grep -q "browser role sign-in: \"$user@example.test has no session here\"" "$dest/log" || { cat "$dest/log"; exit 1; }
    done
done
grep -q 'the selector "#row-Bread h1" has a value outside of quotes' "$dest/log" || { cat "$dest/log"; exit 1; }
echo "Verified $works sign-ins and $fails mistakes on the server of each case"
