#!/usr/bin/env bash
# Runs every migration/verify-*.sh, each one with what it needs, and ends with the ones that fail.
#   migration/verify-all.sh [name ...]      such as `verify-all.sh sources page-bodies`; without names, all of them
# It needs PHP 8.4 or later with pdo_sqlite, pdo_pgsql, pdo_mysql, pcntl and sockets, Composer, Node, cargo and rustfmt,
# FrankenPHP, the vendors of php, tenancy and baseline, the npm packages of baseline with their Chromium, and initdb, pg_ctl, psql and
# pg_dump in the PATH. PostgreSQL refuses root. browser-data-pgsql and browser-data-mysql are verify-browser-data.sh on
# those databases. MySQL is a new server of MariaDB, unless MYSQL_SERVER says user:password@host:port of one that may
# create databases; verify-mysql-template.sh takes the DB_PORT or DB_SOCKET of the caller when there is one.
# PROJECT=folder keeps the Laravel project that the checks share, and uses it again. Each log stays in results8/checks.
set -euo pipefail
cd "$(dirname "$0")/.."
logs=$PWD/results8/checks
mkdir -p "$logs"
work=$(mktemp -d)
cleanup() {
    if [[ -n "${mariadb:-}" ]]; then kill "$mariadb" 2> /dev/null || true; wait "$mariadb" 2> /dev/null || true; fi
    if [[ -f $work/pg/postmaster.pid ]]; then pg_ctl -D "$work/pg" -m immediate stop > /dev/null || true; fi
    rm -rf -- "$work"
}
trap cleanup EXIT
project=${PROJECT:-$work/project}

names=("$@")
if [[ $# -eq 0 ]]; then
    for file in migration/verify-*.sh; do
        name=$(basename "$file" .sh)
        case ${name#verify-} in
            # verify-browser.sh runs the first two, and verify-template.sh the third.
            browser-direct | frontend | mock-boundary | all) ;;
            browser-data) names+=(browser-data browser-data-pgsql browser-data-mysql) ;;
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

free() { php -r '$s=stream_socket_server("tcp://127.0.0.1:0"); echo substr(strrchr(stream_socket_get_name($s,false),":"),1);'; }
# The servers of the checks that don't start one. suite may only use the databases of its tests, and owner any.
mysql_port= pgsql_port=
start_mysql() {
    [[ -z $mysql_port ]] || return 0
    mysql_port=$(free)
    mariadb-install-db --no-defaults --user="$(id -un)" --datadir="$work/mysql" --auth-root-authentication-method=normal > "$logs/mysql-install.log" 2>&1
    mariadbd --no-defaults --user="$(id -un)" --datadir="$work/mysql" --port="$mysql_port" --bind-address=127.0.0.1 --socket="$work/mysql.sock" > "$logs/mysql.log" 2>&1 &
    mariadb=$!
    for _ in $(seq 60); do mariadb-admin --no-defaults --socket="$work/mysql.sock" -uroot ping > /dev/null 2>&1 && break; sleep 0.5; done
    mariadb --no-defaults --socket="$work/mysql.sock" -uroot -e "create user suite@localhost identified by 'suite', owner@localhost identified by 'owner'; grant all on \`testing%\`.* to suite@localhost; grant all on *.* to owner@localhost"
}
start_pgsql() {
    [[ -z $pgsql_port ]] || return 0
    pgsql_port=$(free)
    initdb -U suite -D "$work/pg" -A trust --no-locale -E UTF8 > /dev/null
    pg_ctl -D "$work/pg" -l "$logs/pgsql.log" -o "-h 127.0.0.1 -k '' -p $pgsql_port" -w start > /dev/null
}

failed=()
for name in "${names[@]}"; do
    file=migration/verify-$name.sh
    case $name in
        verify) file=migration/verify.sh ;;
        browser-data-pgsql | browser-data-mysql) file=migration/verify-browser-data.sh ;;
    esac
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
    if [[ $name != mysql-template || -z "${DB_PORT:-}${DB_SOCKET:-}" ]]; then for variable in $(compgen -e DB_ || true); do database+=(-u "$variable"); done; fi
    # Those of each database share what they compile.
    [[ $name != browser-data* ]] || database+=(BUILD="$work/build")
    case $name in
        mysql-template) if [[ -z "${DB_PORT:-}${DB_SOCKET:-}" ]]; then start_mysql; database+=(DB_PORT="$mysql_port" DB_USERNAME=suite DB_PASSWORD=suite); fi ;;
        browser-data-mysql)
            server=${MYSQL_SERVER:-}
            if [[ -z $server ]]; then start_mysql; server=owner:owner@127.0.0.1:$mysql_port; fi
            IFS=:@ read -r user password host port <<< "$server"
            database+=(DB_CONNECTION=mysql DB_HOST="$host" DB_PORT="$port" DB_USERNAME="$user" DB_PASSWORD="$password") ;;
        browser-data-pgsql) start_pgsql; database+=(DB_CONNECTION=pgsql DB_HOST=127.0.0.1 DB_PORT="$pgsql_port" DB_USERNAME=suite) ;;
    esac
    start=$SECONDS
    status=0
    "${database[@]}" bash "$file" ${args[@]+"${args[@]}"} > "$logs/$name.log" 2>&1 < /dev/null || status=$?
    printf '%-24s %-6s %5d s\n' "$name" "$([[ $status == 0 ]] && echo ok || echo "exit $status")" "$((SECONDS-start))"
    if [[ $status != 0 ]]; then failed+=("$name"); tail -n 25 "$logs/$name.log"; fi
done
if [[ ${#failed[@]} -gt 0 ]]; then echo "Failed: ${failed[*]}. Their logs are in results8/checks"; exit 1; fi
echo "Verified ${#names[@]} checks"
