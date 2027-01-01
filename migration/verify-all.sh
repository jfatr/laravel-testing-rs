#!/usr/bin/env bash
# Runs every migration/verify-*.sh, each one with what it needs, and ends with the ones that fail.
#   migration/verify-all.sh [name ...]      such as `verify-all.sh sources page-bodies`; without names, all of them
# It needs PHP 8.4 or later with pdo_sqlite, pdo_pgsql, pdo_mysql, pcntl and sockets, Composer, Node, cargo and rustfmt,
# FrankenPHP, the vendors of php, tenancy and baseline, the npm packages of baseline with their Chromium, and initdb, pg_ctl, psql and
# pg_dump in the PATH. PostgreSQL refuses root. verify-mysql-template.sh says what DB_PORT and DB_PASSWORD are of, and
# verify-model-fixtures.sh takes MYSQL_SERVER or the programs of MariaDB. PROJECT=folder keeps the Laravel project that
# the checks share, and uses it again. Each log stays in results8/checks.
set -euo pipefail
cd "$(dirname "$0")/.."
logs=$PWD/results8/checks
mkdir -p "$logs"
work=$(mktemp -d)
trap 'rm -rf -- "$work"' EXIT
project=${PROJECT:-$work/project}

names=("$@")
if [[ $# -eq 0 ]]; then
    for file in migration/verify-*.sh; do
        name=$(basename "$file" .sh)
        case ${name#verify-} in
            # verify-browser.sh runs the first two, and verify-template.sh the third.
            browser-direct | frontend | mock-boundary | all) ;;
            *) names+=("${name#verify-}") ;;
        esac
    done
    names+=(verify)
fi

# Some checks build without incremental data, and the same crate with it is another build. What they all leave is some
# ten test programs for each one, which without debug information fit in the disk of a small machine.
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=${CARGO_PROFILE_DEV_DEBUG:-0}
cargo build --locked --bin cargo-laravel-test
target=$(cargo metadata --no-deps --format-version 1 | php -r 'echo json_decode(stream_get_contents(STDIN))->target_directory;')
export PATH="$target/debug:$PATH"
if [[ ! -d $project/vendor ]]; then
    bash migration/skeleton.sh "$project" laravel/octane:^2 laravel/mcp laravel/pennant livewire/livewire inertiajs/inertia-laravel webklex/php-imap aws/aws-sdk-php -- \
        pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 pestphp/pest-plugin-browser:^5 mockery/mockery fakerphp/faker laravel-json-api/testing
fi
# The Playwright that the browser of the baseline is of.
if [[ ! -d $project/node_modules/playwright ]]; then
    playwright=$(node -p 'require("./baseline/node_modules/playwright-core/package.json").version')
    npm install --prefix "$project" --no-save --no-audit --no-fund --silent "playwright@$playwright" typescript@^7.1
fi
export LARAVEL_TEST_TYPESCRIPT=${LARAVEL_TEST_TYPESCRIPT:-$project/node_modules/typescript}

failed=()
for name in "${names[@]}"; do
    file=migration/verify-$name.sh
    [[ $name != verify ]] || file=migration/verify.sh
    test -f "$file" || { echo "No check $name" >&2; exit 2; }
    case $name in
        browser-pennant | hybrid | models) args=("$project") ;;
        model-fixtures) args=(pgsql sqlite mysql) ;;
        # The first compares Pest with the engines only when it has one.
        browser-roles | values) args=("$project/vendor/autoload.php") ;;
        # Those that take the autoload of a project say so themselves.
        *) args=(); if grep -qE '\$\{1:\?[^}]*([Aa]utoload|vendor)' "$file"; then args=("$project/vendor/autoload.php"); fi ;;
    esac
    # The DB_* of the caller are those of that check: the others have a server of their own, and Laravel would read these.
    database=(env)
    [[ $name == mysql-template ]] || for variable in $(compgen -e DB_ || true); do database+=(-u "$variable"); done
    start=$SECONDS
    status=0
    "${database[@]}" bash "$file" ${args[@]+"${args[@]}"} > "$logs/$name.log" 2>&1 < /dev/null || status=$?
    printf '%-24s %-6s %5d s\n' "$name" "$([[ $status == 0 ]] && echo ok || echo "exit $status")" "$((SECONDS-start))"
    if [[ $status != 0 ]]; then failed+=("$name"); tail -n 25 "$logs/$name.log"; fi
done
if [[ ${#failed[@]} -gt 0 ]]; then echo "Failed: ${failed[*]}. Their logs are in results8/checks"; exit 1; fi
echo "Verified ${#names[@]} checks"
