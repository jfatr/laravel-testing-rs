#!/usr/bin/env bash
# Disposable clusters. Uses only newly initialized data directories.
set -euo pipefail
cd "$(dirname "$0")"
: "${MYSQL_BASE:?Set MYSQL_BASE to the MySQL install directory}"
if [[ "${FIXTURES_ONLY:-0}" != 1 ]]; then
    : "${TENANCY_RS:?Set TENANCY_RS to a local checkout of laravel-tenancy-rs}"
fi
D=$(mktemp -d /tmp/tenlab.XXXXXXXX)
cleanup(){
 if [[ -n ${mpid:-} ]]; then kill "$mpid" 2>/dev/null || true; wait "$mpid" || true; fi
 if [[ -f $D/pg/postmaster.pid ]]; then pg_ctl -D "$D/pg" -m fast stop || return; fi
 rm -rf -- "$D"
}
trap cleanup EXIT
port(){ python3 -c "import socket; s=socket.socket();s.bind(('127.0.0.1',0));print(s.getsockname()[1])"; }
export LAB_PG_PORT=$(port)
export LAB_MY_PORT=$(port)
export LAB_PG_USER=tenlab LAB_MY_USER=root LAB_PG_PASSWORD='' LAB_MY_PASSWORD=''
initdb -U tenlab -D "$D/pg" -A trust --no-locale -E UTF8 >/dev/null
pg_ctl -D "$D/pg" -l "$D/pg.log" -o "-h 127.0.0.1 -k '' -p $LAB_PG_PORT" start || { cat "$D/pg.log"; exit 1; }
createdb -h 127.0.0.1 -p "$LAB_PG_PORT" -U tenlab tenancy_central
printf 'CREATE DATABASE tenancy_central;\n' > "$D/start.sql"
mysqldbin="$MYSQL_BASE/bin/mysqld"
if [[ ! -x "$mysqldbin" ]];then mysqldbin="$MYSQL_BASE/sbin/mysqld";fi
opts=(--no-defaults --basedir="$MYSQL_BASE" --datadir="$D/my" --socket= --pid-file="$D/my.pid" --bind-address=127.0.0.1 --port="$LAB_MY_PORT" --mysqlx=OFF --log-error="$D/mysql.log" --secure-file-priv=NULL --skip-log-bin)
"$mysqldbin" "${opts[@]}" --initialize-insecure || { tail "$D/mysql.log";exit 1; }
"$mysqldbin" "${opts[@]}" --init-file="$D/start.sql" &
mpid=$!
for i in {1..100}; do kill -0 "$mpid" 2>/dev/null || break; if grep -q 'ready for connections' "$D/mysql.log";then break;fi;sleep .1;done
grep -q 'ready for connections' "$D/mysql.log" || { tail "$D/mysql.log";exit 1; }
export TENANCY_TEST_POSTGRES_URL="postgres://tenlab@127.0.0.1:$LAB_PG_PORT/tenancy_central"
export TENANCY_TEST_MYSQL_URL="mysql://root@127.0.0.1:$LAB_MY_PORT/tenancy_central"
unset DATABASE_URL DB_URL PHP_BASE_URL RUST_BASE_URL
if [[ "${FIXTURES_ONLY:-0}" == 1 ]]; then
    cd ..
    mkdir -p results8
    for db in sqlite pgsql mysql; do
        cargo laravel-test --server octane --suite recovery --workers 1 --redis --database "$db" --report "results8/recovery-$db.json"
        cargo laravel-test --server octane --suite isolated --workers 4 --redis --database "$db" --max-requests 13 --repeat 3 --reuse-pool --report "results8/warm-$db.json"
    done
    exit 0
fi
export CARGO_PROFILE_TEST_DEBUG=0 CARGO_INCREMENTAL=0
args=(--locked --manifest-path "$TENANCY_RS/Cargo.toml" --features testing,database-postgres,database-mysql)
unset DATABASE_URL DB_URL PHP_BASE_URL
cargo test "${args[@]}" --test testing -- --test-threads=1
cargo test "${args[@]}" --test postgres --test mysql -- --ignored --test-threads=1
if [[ "${R8:-0}" == 1 ]]; then
    cd ..
    unset CARGO_PROFILE_TEST_DEBUG CARGO_INCREMENTAL
    mkdir -p results8
    for db in sqlite pgsql mysql; do
        cargo laravel-test --server octane --suite recovery --workers 1 --redis --database "$db" --report "results8/recovery-$db.json"
        cargo laravel-test --server octane --suite isolated --workers 4 --redis --database "$db" --max-requests 13 --repeat 3 --report "results8/$db.json"
    done
else
    python3 run.py
fi
