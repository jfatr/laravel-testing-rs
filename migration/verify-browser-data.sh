#!/usr/bin/env bash
# The same browser tests, with their data in Rust, against an application in PHP and its port to laravel-rust:
# what they say against Pest, the rows that they write, differences planted in the port, models that change,
# a server that doesn't start, and 8 cases at once.
# Usage: bash migration/verify-browser-data.sh
# It needs PHP 8.4 or later with pdo_sqlite, Composer, Node with baseline's packages and browser, and cargo. It
# uses SQLite; for another database give DB_CONNECTION (pgsql, mysql or mariadb), DB_HOST, DB_PORT, DB_USERNAME
# and DB_PASSWORD of a user that creates databases, and a database `pest_testing`. The first build takes some
# minutes. KEEP=1 keeps the folder, and WORK=/that/folder uses it again.
set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
fixtures=$root/migration/fixtures/browser-data
work=${WORK:-$(mktemp -d)}
# As the command says it: the temporary folder of macOS is behind a link.
work=$(cd "$work" && pwd -P)
cleanup() { if [[ -n "${KEEP:-}${WORK:-}" ]]; then echo "Kept $work"; else rm -rf -- "$work"; fi; }
trap cleanup EXIT
driver=${DB_CONNECTION:-sqlite}
case $driver in pgsql) feature=postgres ;; mysql | mariadb) feature=mysql ;; *) feature=sqlite ;; esac

if [[ ! -d $work/app/vendor ]]; then
    (
        cd "$work"
        export COMPOSER_ALLOW_SUPERUSER=1
        composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
        cd app
        rm -rf tests/Unit/* tests/Feature/*
        composer remove --dev phpunit/phpunit --no-interaction --quiet
        composer config allow-plugins.pestphp/pest-plugin true
        composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 pestphp/pest-plugin-browser:^5 -W --no-interaction --quiet
        perl -pi -e "s/'timezone' => .*/'timezone' => 'Europe\/Madrid',/" config/app.php
        perl -ni -e 'print unless /DB_CONNECTION|DB_DATABASE/' phpunit.xml
        ln -sfn "$root/baseline/node_modules" node_modules
        rm -f database/migrations/*_create_personal_access_tokens_table.php
    )
fi
cp -R "$fixtures/app" "$fixtures/api" "$fixtures/laravel-testing.toml" "$work/"
cd "$work"
mkdir -p translated
perl -pi -e "s/^default = .*/default = [\"$feature\"]/" api/Cargo.toml
cat > app/.env.testing <<ENV
APP_ENV=testing
APP_KEY=base64:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=
APP_DEBUG=true
DB_CONNECTION=$driver
DB_HOST=${DB_HOST:-127.0.0.1}
DB_PORT=${DB_PORT:-}
DB_USERNAME=${DB_USERNAME:-}
DB_PASSWORD=${DB_PASSWORD:-}
SESSION_DRIVER=file
CACHE_STORE=array
ENV
cp app/.env.testing app/.env
{
    sed '/^\[browser\]/,$d' laravel-testing.toml
    echo '[env]'
    grep '^DB_' app/.env.testing | sed 's/=\(.*\)/ = "\1"/'
    printf '\n[browser]\ncrate = "api"\nworkers = 8\n'
} > config.toml && mv config.toml laravel-testing.toml

mkdir -p driver
ln -sfn "$(command -v node)" driver/node
ln -sfn "$root/baseline/node_modules/playwright-core" driver/package
export PLAYWRIGHT_DRIVER_PATH=$work/driver PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1 CARGO_INCREMENTAL=0 APP_ENV=testing
unset AI_AGENT CLAUDECODE CLAUDE_CODE_CHILD_SESSION LARAVEL_TEST_BROWSER_ENGINE || true
export PAO_DISABLE=1
(cd "$root" && cargo build --locked --bin cargo-laravel-test)
bin=$(cd "$root" && cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')/debug/cargo-laravel-test
home=$work/.laravel-test/browser
browser() { "$bin" laravel-test suite browser "$@"; }
# What the report of a run says of each case, in lines of `verdict: case`.
verdicts() { php -r 'foreach (json_decode(file_get_contents($argv[1]))->cases as $case) echo $case->verdict, ": ", $case->case, "\n";' "$1" | sort; }
die() { echo "$*" >&2; exit 1; }
# compare NAME [ARGUMENT]...: the report in NAME.json, whether the cases pass or not.
compare() { local name=$1; shift; browser compare --report "$work/$name.json" "$@" > "$work/$name.log" 2>&1 || grep -q '^Error: Browser tests failed' "$work/$name.log" || { cat "$work/$name.log"; exit 1; }; verdicts "$work/$name.json" > "$work/$name.txt"; }
same() { diff "$1" "$2" || die "$3"; }

echo '1. Pest, with the rows that each case leaves'
rm -rf rows && mkdir -p rows/php rows/rust
if [[ $driver == sqlite ]]; then rm -f pest.sqlite && touch pest.sqlite; pest_database=$work/pest.sqlite; else pest_database=pest_testing; fi
cat >> app/tests/Pest.php <<PHP
require_once '$fixtures/checks/rows.php';
pest()->afterEach(function () {
    file_put_contents('$work/rows/php/'.preg_replace('/\W+/', '_', preg_replace('/^it /', '', \$this->getPrintableTestCaseMethodName())).'.json', json_encode(rows(DB::connection()->getPdo(), app('encrypter')->getKey())));
})->in('Browser');
PHP
(cd app && DB_DATABASE=$pest_database vendor/bin/pest --colors=never --no-coverage tests/Browser) > pest.log 2>&1 || true
cp "$fixtures/app/tests/Pest.php" app/tests/Pest.php
# Pest leaves out the time of a case that takes none.
perl -ne 'print "passes: $1\n" if /^ *✓ (.*?\S)(?: +[\d.]+s)? *$/; print "fails: $1\n" if /^ *⨯ (.*?\S)(?: +[\d.]+s)? *$/' pest.log | sort > pest.txt
[[ $(grep -c '^passes' pest.txt) -ge 24 && $(grep -c '^fails' pest.txt) -ge 14 ]] || { cat pest.log; exit 1; }

echo '2. Both applications, on both engines, with one file'
compare playwright
LARAVEL_TEST_BROWSER_ENGINE=direct compare direct
for side in php rust; do
    grep -Fq "its output is in $home/run-$side.log" "$work/direct.log" || die "$(cat "$work/direct.log")"
done
php -r '
    $report = json_decode(file_get_contents($argv[1]), true, flags: JSON_THROW_ON_ERROR);
    foreach (["php", "rust"] as $side) {
        $paths = $report["runs"][$side] ?? [];
        $log = "$argv[2]/run-$side.log";
        $results = "$argv[2]/results-$side.jsonl";
        if ($paths !== ["log" => $log, "results" => $results] || !is_readable($log) || !is_readable($results)) {
            throw new RuntimeException("Missing run evidence for $side");
        }
    }
' "$work/direct.json" "$home"
files() { php -r 'echo json_encode(json_decode(file_get_contents($argv[1]))->files, JSON_PRETTY_PRINT);' "$1"; }
[[ $(files playwright.json) == "$(files direct.json)" ]] || die 'The engines ran different files'
same playwright.txt direct.txt 'The engines differ'
grep -q "^didn't run\|^only " playwright.txt && die "$(cat playwright.log)"
# No case that Pest fails passes here, and no other fails.
{ grep "^passes" playwright.txt | sed 's/^passes on both/passes/'; grep '^fails' playwright.txt | sed 's/^fails on both/fails/'; } | sort > ours.txt
[[ -z $(comm -13 pest.txt ours.txt) ]] || die "Pest says otherwise of: $(comm -13 pest.txt ours.txt)"
[[ $(grep -c '^passes' ours.txt) == 19 && $(grep -c '^fails' ours.txt) == 14 && $(grep -c "^can't" playwright.txt) == 7 ]] || die "$(cat playwright.txt)"

# The reported Pest name reruns the same failed case, alone on each side.
compare one tests/Browser/MistakesTest.php --case 'it expects another text'
grep -Fxq 'fails on both: it expects another text' "$work/one.txt"
[[ $(wc -l < "$work/one.txt") -eq 1 ]] || die 'The exact case selected other tests'
for side in php rust; do
    [[ $(wc -l < "$home/results-$side.jsonl") -eq 1 ]] || die "Another case ran on $side"
done
if browser compare --case 'expects another text' > "$work/unknown-case.log" 2>&1; then
    die 'A partial browser case name was accepted'
fi
grep -Fq 'No browser case named' "$work/unknown-case.log"

echo '3. The rows that Rust writes for the application in PHP'
browser php > php.log 2>&1 || true
case $driver in
    sqlite) lane=$home/1.sqlite ;;
    *)
        template=$(sed -n 's/^    pub const TEMPLATE: &str = "\([^"]*\)";$/\1/p' "$home/php/tests/suite.rs")
        [[ -n $template ]] || die 'The PHP browser crate has no template database'
        lane=${template}_1
        ;;
esac
one() { (cd "$home/php" && CARGO_TARGET_DIR=$home/target cargo test --quiet --test suite -- --exact "$1") > one.log 2>&1; }
for test in $(php -r 'foreach (file($argv[1]) as $line) { $row = json_decode($line); if ($row->status === "passed") echo $row->case, "\n"; }' "$home/results-php.jsonl"); do
    one "$test" || { cat one.log; exit 1; }
    (cd app && DB_DATABASE=$lane php "$fixtures/checks/rows.php" dump "$work/app" "$work/rows/rust/${test##*__pest_}.json")
done
for file in rows/rust/*.json; do mv "$file" "$(sed -E 's#rows/rust/[0-9]+_#rows/rust/#' <<< "$file")"; done
php "$fixtures/checks/rows.php" compare rows/php rows/rust

echo '4. Differences planted in the application in Rust'
# planted NAME FILE FROM TO CASES...: only those cases tell the two applications apart.
planted() {
    local name=$1 file=$2 from=$3 to=$4; shift 4
    grep -qF -- "$from" "api/$file" || die "$file doesn't have: $from"
    FROM=$from TO=$to php -r 'file_put_contents($argv[1], str_replace(getenv("FROM"), getenv("TO"), file_get_contents($argv[1])));' "api/$file"
    compare "$name" tests/Browser/ProjectTest.php
    cp "$fixtures/api/$file" "api/$file"
    printf 'only PHP passes: %s\n' "$@" | sort > expected.txt
    grep '^only' "$name.txt" > found.txt || true
    same expected.txt found.txt "$name wasn't found in its cases"
    [[ $(grep -c '^passes on both' "$name.txt") == $((9 - $#)) ]] || die "$(cat "$name.log")"
}
planted text resources/views/me.html 'Hello' 'Hi' 'it signs a user in'
planted observer src/models/project.rs 'self.reference = format!("PRJ-{}", self.name.to_string().to_uppercase());' '' 'it sees a change made after the visit' 'it renames with the effects of the observer'
planted status src/lib.rs '.status(Status::Active)' '.status(Status::Done)' 'it renames with the effects of the observer'

echo '5. An application in PHP that changed'
browser php tests/Browser/ProjectTest.php > /dev/null
case_id=$(php -r 'echo json_decode(file($argv[1])[0])->case;' "$home/results-php.jsonl")
one "$case_id" || { cat one.log; exit 1; }
migration=$(cd app && ls database/migrations/*_desk_tables.php | head -1)
for file in app/Models/Task.php app/Models/Workspace.php app/Observers/ProjectObserver.php app/Enums/Status.php database/factories/TaskFactory.php "$migration"; do
    cp "app/$file" kept.php
    echo '// changed' >> "app/$file"
    # The tests alone, without the command that writes the models again.
    if one "$case_id"; then die "Old models ran after a change of $file"; fi
    grep -qF "changed after its models were written in Rust ($file" one.log || { cat one.log; exit 1; }
    cp kept.php "app/$file"
    one "$case_id" || { cat one.log; exit 1; }
done
mkdir -p app/tests/Changed
cat > app/tests/Changed/ChangedTest.php <<'PHP'
<?php
it('takes the estimate of the factory', function () {
    $task = App\Models\Task::factory()->create();

    visit("/projects/{$task->project_id}")->assertSeeIn("#task-{$task->id} .estimate", '9.75');
});
PHP
perl -pi -e 's/^crate = "api"/crate = "api"\ntests = ["tests\/Changed"]/' laravel-testing.toml
if browser php > changed.log 2>&1; then die 'The factory gave a value that it does not have'; fi
perl -pi -e "s/'1.50'/'9.75'/" app/database/factories/TaskFactory.php
browser php > changed.log 2>&1 || { cat changed.log; exit 1; }
grep -q '^Writing the models of the application in PHP again: .*TaskFactory.php' changed.log || die "$(cat changed.log)"
cp "$fixtures/app/database/factories/TaskFactory.php" app/database/factories/

echo '6. A server that does not start, and 8 cases at once'
rm -rf app/tests/Changed && mkdir -p app/tests/Many bin
perl -pi -e 's/tests\/Changed/tests\/Many/' laravel-testing.toml
php -r '
echo "<?php\nuse App\\Models\\{Project, Tag, Task, User, Workspace};\n";
for ($i = 0; $i < 48; $i++) { $n = $i % 4 + 1; $more = $n + 1; echo <<<PHP

    it("has only its rows $i", function () {
        expect(Project::withTrashed()->count())->toBe(0)->and(User::count())->toBe(0)->and(Tag::count())->toBe(0);
        \$project = Project::factory()->has(Task::factory()->count($n))->create(["name" => "Mine $i"]);
        \$project->tags()->attach(Tag::factory()->create(["name" => "same"]));

        visit("/")->assertSeeIn("#total", "1 projects")->assertSee("Mine $i")->assertSee("$n tasks")->click("Mine $i")->fill("title", "More")->press("Add")->assertSee("More");

        expect(Task::count())->toBe($more)->and(Workspace::count())->toBe(1)->and(User::count())->toBe(1);
    });

    PHP; }' > app/tests/Many/ManyTest.php
for round in $(seq "${ROUNDS:-3}"); do
    compare "many$round"
    [[ $(grep -c '^passes on both' "many$round.txt") == 48 ]] || { cat "many$round.log"; exit 1; }
done
printf '#!/bin/sh\ncase "$*" in *browser-server.php*) echo no server >&2; exit 1;; esac\nexec "%s" "$@"\n' "$(command -v php)" > bin/php
chmod +x bin/php
PATH=$work/bin:$PATH compare lost
[[ $(grep -c "^didn't run" lost.txt) == 48 ]] || die "Without a server: $(cat lost.log)"
echo "Verified the browser cases with their data in Rust against both applications on $driver"
