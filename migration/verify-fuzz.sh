#!/usr/bin/env bash
# Run random Pest programs with Pest and translated, and compare each case: its result and
# the line of its failure. First, migration/fuzz/KnownTest.php: what was translated wrong once.
# Usage: bash migration/verify-fuzz.sh
# SEED=1 FILES=4 CASES=60 are the programs, the same ones every time. Another SEED gives others.
# Only the generated programs are fixed. Composer resolves Laravel, Pest and Octane within
# the requested ranges on each run. The watchdog needs Linux /proc and PHP posix.
# It needs PHP 8.5 with pdo_sqlite, Composer, cargo and rustfmt. KEEP=1 keeps the folder, whose
# programs `php migration/fuzz/reduce.php` makes smaller.
set -euo pipefail
[[ -r /proc/self/cmdline ]] || { echo "verify-fuzz requires Linux /proc" >&2; exit 1; }
cd "$(dirname "$0")/.."
fuzz=$PWD/migration/fuzz
work=$(mktemp -d)
cleanup() { if [[ "${KEEP:-0}" == 1 ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi; }
trap cleanup EXIT

# A partial log and failures on the same line must not look like a successful comparison.
php -r '
require $argv[1];
$message="Failed asserting that 1 is identical to 2.";
if (!anotherAssertion($message,"toBe: got Int(1), expected Int(3)") ||
    !anotherAssertion($message,"toBeTrue: got Bool(false), expected Null") ||
    anotherAssertion($message,"toBe: got Int(1), expected Int(2)")) exit(1);
foreach (["false is true","true is false","false is null","1 is of type string"] as $predicate) {
    $message="Failed asserting that $predicate.";
    if (anotherAssertion($message,$message) ||
        !anotherAssertion($message,"toBeTrue: got Bool(false), expected Null") ||
        !anotherAssertion($message,"Failed asserting that false is of type array.")) exit(1);
}
$cases = array_fill_keys(["tests/A.php: missing","tests/A.php: stopped","tests/A.php: transport"],
    ["status"=>"fail","line"=>1,"message"=>"assertion"]);
$log = "FAIL 0.1 s tests/A.php: stopped\n  at tests/A.php:1: test\n  PestRustUnit\\Stopped\n".
       "FAIL 0.1 s tests/A.php: transport\n  no application is running";
$report = $argv[2]."/report.json";
file_put_contents($report,json_encode(["expected"=>2,"success"=>false,"failed"=>["a","b"],"completed_batches"=>1,"batches"=>1]));
$callback = "FAIL 0.1 s tests/A.php: callback\n  at tests/A.php:9: call\n  ServiceException at PHP binding 1 - toBe at PHP line 3 (PHPUnit\\Framework\\ExpectationFailedException)";
[$rows]=rustResults($callback,$report);
$expected=$rows;
foreach ($expected as &$row) { $row["line"]=3; $row["message"]="PHPUnit\\Framework\\ExpectationFailedException: assertion"; }
unset($row);
if (array_column(compareResults($argv[2],$expected,$callback,$report,1)["rust"],"line")!==[3]) exit(1);
$result = compareResults($argv[2],$cases,$log,$report,23);
$kinds = array_column($result["differences"],"kind");
sort($kinds);
if ($kinds!==["incomplete run","missing result","runner error","runner error"]) exit(1);
' "$fuzz/compare.php" "$work"

skeleton() (
    set -e
    cd "$work"
    composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
    cd app
    rm -rf tests/Unit/* tests/Feature/*
    composer remove --dev phpunit/phpunit --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet
)
skeleton &
skeleton=$!
if [[ -z "${CARGO_LARAVEL_TEST:-}" ]]; then
    cargo build --locked --bin cargo-laravel-test
    CARGO_LARAVEL_TEST=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
fi
export CARGO_LARAVEL_TEST
wait "$skeleton"

mkdir "$work/translated" "$work/app/app/Fz"
cp "$fuzz"/app/*.php "$work/app/app/Fz/"
printf "<?php\n\npest()->extend(Tests\\TestCase::class)->in('Feature', 'Unit');\n" > "$work/app/tests/Pest.php"
cat > "$work/laravel-testing.toml" <<'TOML'
root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "fuzz_testing"
workers = 2
codegen = "llvm"
timeout = 20

[translate]
helpers = ["tests/Pest.php"]
sources = ["app/Fz"]

[env]
DB_CONNECTION = "sqlite"
CACHE_STORE = "array"
SESSION_DRIVER = "array"
QUEUE_CONNECTION = "sync"
MAIL_MAILER = "array"
TOML

compare() { php "$fuzz/compare.php" "$work" | tee "$work/log"; }
cp "$fuzz/KnownTest.php" "$work/app/tests/Feature/"
compare
# Keep skipped indexes and ambiguous reference bindings out of generated tests.
if grep -Eq "^REFUSED .*: (array after (new key|increment|nested key)|reference capture after key|unrelated capture after key|collection put|collection factory put|date factory):" "$work/log"; then exit 1; fi
grep -qE '^REFUSED tests/Feature/KnownTest.php: nullsafe index: line [0-9]+ unknown variable$' "$work/log"
grep -q '^  refused 44: ambiguous output order$' "$work/log"
grep -q '^45 Pest cases in review$' "$work/log"
grep -qE '^[0-9]+ cases compared \(\{"fail":[0-9]+,.*, 0 different, 45 programs refused' "$work/log"
rm "$work/app/tests/Feature/KnownTest.php"
# These cases must stop before PHPUnit compares generated eval locations.
# Keep them separate from the programs whose failures must agree with Pest.
cp "$fuzz/ClosureComparisonTest.php" "$work/app/tests/Feature/"
php -r '
require $argv[1];
$result=compareProject($argv[2]);
$guards=11;
if ($result["cases"]!==$guards || count($result["differences"])!==$guards ||
    array_column($result["differences"],"kind")!==array_fill(0,$guards,"runner error") ||
    substr_count($result["log"],"PestRustUnit\\Stopped: Closure equality needs the original declaration")<$guards) {
    fwrite(STDERR,$result["log"]);
    exit(1);
}
' "$fuzz/compare.php" "$work"
rm "$work/app/tests/Feature/ClosureComparisonTest.php"
php "$fuzz/generate.php" "${SEED:-1}" "${FILES:-4}" "${CASES:-60}" "$work/app/tests/Feature" "$work/app/vendor/autoload.php"
compare
grep -q '"fail":' "$work/log"
