#!/usr/bin/env bash
# Writes the models of migration/fixtures/models, runs the same steps in PHP and in Rust and compares
# every row that they leave, on PostgreSQL, SQLite and MariaDB or MySQL.
#   migration/verify-model-fixtures.sh [pgsql|sqlite|mysql]...
# It needs PHP 8.4 with the PDO of each database, Composer, cargo and rustfmt. PostgreSQL and MariaDB are
# servers of its own (initdb and pg_ctl, mariadb-install-db and mariadbd), unless PG_SERVER or MYSQL_SERVER
# says user:password@host:port, whose databases models_fixture, models_tenant and billing it replaces.
# WORK=folder keeps what it installs and builds for the next run; STEPS=name,name runs those steps alone.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
fixture=$root/migration/fixtures/models
if [[ -n "${WORK:-}" ]]; then mkdir -p "$WORK"; work=$(cd "$WORK" && pwd); else work=$(mktemp -d); fi
servers=()
cleanup() {
    for server in ${servers[@]+"${servers[@]}"}; do kill "$server" 2> /dev/null || true; done
    [[ -f $work/pg/postmaster.pid ]] && pg_ctl -D "$work/pg" -m immediate stop > /dev/null || true
    [[ -n "${WORK:-}" ]] || rm -rf -- "$work"
}
trap cleanup EXIT
free() { php -r '$s=stream_socket_server("tcp://127.0.0.1:0"); echo substr(strrchr(stream_socket_get_name($s,false),":"),1);'; }

mkdir -p "$work/app" "$work/crate" "$work/out"
cp -R "$fixture/app/." "$work/app"
mkdir -p "$work/app/bootstrap/cache" "$work/app/storage/logs" "$work/app/storage/framework/cache" "$work/app/storage/framework/views"
(cd "$work/app" && if [[ -d vendor ]]; then composer dump-autoload --quiet; else composer install --no-interaction --prefer-dist --quiet; fi)

# A JSON with a random value is compared in the rest of it.
printf '{"listings":[{"id":1,"shape":{"unit":"cm","width":3}}]}' > "$work/out/shape-1.json"
printf '{"listings":[{"id":1,"shape":{"unit":"cm","width":8}}]}' > "$work/out/shape-2.json"
printf '{"listings":[{"id":1,"shape":{"width":5}}]}' > "$work/out/shape-rust.json"
if php "$fixture/compare.php" "$work/out/shape-rust.json" "$work/out/shape-1.json" "$work/out/shape-2.json" > /dev/null; then echo "a JSON without one of its keys passes" >&2; exit 1; fi
# An object is no list, and a random value has the shape of those that PHP gives.
tells() {
    printf '{"probes":[{"id":1,%s}]}' "$1" > "$work/out/shape-1.json"
    printf '{"probes":[{"id":1,%s}]}' "$2" > "$work/out/shape-2.json"
    printf '{"probes":[{"id":1,%s}]}' "$3" > "$work/out/shape-rust.json"
    if php "$fixture/compare.php" "$work/out/shape-rust.json" "$work/out/shape-1.json" "$work/out/shape-2.json" > /dev/null; then echo "$3 passes for $1" >&2; exit 1; fi
}
tells '"shape":{}' '"shape":{}' '"shape":[]'
tells '"shape":[{"born":"l"}]' '"shape":[{"born":"l"}]' '"shape":{"0":{"born":"l"}}'
tells '"code":"123"' '"code":"456"' '"code":""'

export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$work/target}
asked=${STEPS:-}
drivers=()
# After SQLite, the steps that look at the clock once more where it is not that of UTC.
for driver in "${@:-pgsql}"; do drivers+=("$driver"); if [[ $driver == sqlite ]]; then drivers+=(clocks); fi; done
for driver in "${drivers[@]}"; do
    unset DB_BILLING APP_TIMEZONE STEPS
    if [[ -n $asked ]]; then export STEPS=$asked; fi
    only_clocks=
    if [[ $driver == clocks ]]; then only_clocks=1 driver=sqlite; export APP_TIMEZONE=Europe/Madrid STEPS=clocks; fi
    export CACHE_STORE=array APP_KEY=base64:QUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUFBQUE=
    export FIXTURE_DRIVER=$driver DB_DATABASE=models_fixture DB_TENANT=models_tenant
    case "$driver" in
        pgsql)
            if [[ -z "${PG_SERVER:-}" ]]; then
                port=$(free)
                [[ -f "$work/pg/PG_VERSION" ]] || initdb -U suite -D "$work/pg" -A trust --no-locale -E UTF8 > /dev/null
                pg_ctl -D "$work/pg" -l "$work/pg.log" -o "-h 127.0.0.1 -k '' -p $port" -w start > /dev/null
                PG_SERVER=suite:suite@127.0.0.1:$port
            fi
            server=$PG_SERVER
            PGPASSWORD=$(cut -d: -f2 <<< "${server%@*}") psql -qh "$(cut -d: -f1 <<< "${server#*@}")" -p "${server##*:}" -U "${server%%:*}" -d postgres -c 'drop database if exists models_fixture' -c 'create database models_fixture' 2> /dev/null
            export DATABASE_URL=postgres://$server/models_fixture TENANT_URL=postgres://$server/models_fixture ;;
        mysql)
            if [[ -z "${MYSQL_SERVER:-}" ]]; then
                port=$(free)
                mariadb-install-db --no-defaults --user="$(id -un)" --datadir="$work/mysql" --auth-root-authentication-method=normal > /dev/null
                mariadbd --no-defaults --user="$(id -un)" --datadir="$work/mysql" --port="$port" --bind-address=127.0.0.1 --socket="$work/mysql.sock" > "$work/mysql.log" 2>&1 &
                servers+=($!)
                for _ in $(seq 60); do mariadb-admin --no-defaults --socket="$work/mysql.sock" -uroot ping > /dev/null 2>&1 && break; sleep 0.5; done
                # A new server has an anonymous user of localhost, which goes before the one of every host.
                mariadb --no-defaults --socket="$work/mysql.sock" -uroot -e "create or replace user suite@'%' identified by 'suite', suite@localhost identified by 'suite'; grant all on *.* to suite@'%', suite@localhost"
                MYSQL_SERVER=suite:suite@127.0.0.1:$port
            fi
            server=$MYSQL_SERVER
            php -r '[$user, $password, $host, $port] = preg_split("/[:@]/", $argv[1]); (new PDO("mysql:host=$host;port=$port", $user, $password))->exec("create database if not exists models_fixture");' "$server"
            export DATABASE_URL=mysql://$server/models_fixture TENANT_URL=mysql://$server/models_tenant ;;
        sqlite)
            server=
            export DB_DATABASE=$work/central.sqlite DB_TENANT=$work/tenant.sqlite DB_BILLING="$work/bill'ing.sqlite"
            export DATABASE_URL=sqlite://$DB_DATABASE TENANT_URL=sqlite://$DB_TENANT ;;
        *) echo "No driver $driver" >&2; exit 2 ;;
    esac
    if [[ -n "$server" ]]; then
        export DB_USERNAME=${server%%:*} DB_PASSWORD DB_HOST DB_PORT=${server##*:}
        DB_PASSWORD=$(cut -d: -f2 <<< "${server%@*}"); DB_HOST=$(cut -d: -f1 <<< "${server#*@}")
    fi
    fresh() { if [[ $driver == sqlite ]]; then for file in "$DB_DATABASE" "$DB_TENANT" "$DB_BILLING"; do rm -f "$file"; touch "$file"; done; fi; php "$work/app/setup.php"; }
    out=$work/out/$driver${only_clocks:+-clocks}
    mkdir -p "$out"
    fresh
    rm -rf "$work/crate/src" "$work/crate/tests"
    cp -R "$fixture/crate/." "$work/crate"
    php "$root/migration/models.php" "$work/app" "$work/crate/src" > "$out/models.log"
    cp "$work/crate/src/report.json" "$out/report.json"
    cargo test --quiet --no-run --manifest-path "$work/crate/Cargo.toml"
    # shellcheck disable=SC2086
    IFS=, read -ra only <<< "${STEPS:-}"
    # Four times, to know which values are random: two runs now and then give a field the same word.
    for run in 1 2 3 4; do
        fresh
        php "$work/app/steps.php" ${only[@]+"${only[@]}"} > "$out/php-$run.ended"
        php "$work/app/dump.php" > "$out/php-$run.json"
    done
    fresh
    STEPS_OUT=$out/rust.ended cargo test --quiet --manifest-path "$work/crate/Cargo.toml" > "$out/rust.log" 2>&1 || { cat "$out/rust.log"; exit 1; }
    php "$work/app/dump.php" > "$out/rust.json"
    php "$fixture/compare.php" "$out/rust.json" "$out"/php-[1-4].json || { cat "$out/rust.log"; exit 1; }
    diff <(tr -d ' ' < "$out/php-1.ended") <(tr -d ' ' < "$out/rust.ended"; echo)
    # Only what the row writes has the fraction of its model: a query has the format of the database.
    if [[ -n $only_clocks && $(grep -c 'dates::finely' "$work/crate/src/models/ticking.rs") != 1 ]]; then echo "a query of Ticking binds a fraction" >&2; exit 1; fi
    if [[ -n $only_clocks ]]; then echo "models on $driver in $APP_TIMEZONE: the clocks leave the same rows"; continue; fi
    # What a test may count on, by name.
    php "$root/migration/models.php" --safe "$work/crate/src" User::factory TicketFactory OrderFactory BookingFactory::enlarged Ticket::close Ticket.urgent Order::sortedLines > "$out/safe.json" || { cat "$out/safe.json"; exit 1; }
    # Those of Edge do something around the write that Rust doesn't.
    for name in OrderLine::update OrderLine Order::delete Nobody Ticket::nothing Vault::delete Vault::restore Safe::delete Club::update Twig::mark Shelf::factory Pen::finish Paper::delete Paper::restore Memo::create Page::create Hit::create ProbeDigest::create Heard::create PairGiver::create ShoutGiven::create CachedRead::create Undead::finish Undead::follow Undead::caught Undead::purged Order::deleteChildren Undead::doubt Undead::keeps ZPetFactory::slipped AOwnerFactory::kinded AOwnerFactory::shaped ATagFactory::paid ABadgeFactory::paid AUnitFactory::yen AChildFactory::yen APricedFactory::dinar ATwiceFactory::dear AHemFactory::spread APairFactory::kinded APairFactory::copied AEcho::factory ATaggedFactory::noted AHostFactory::turned AHeir::factory AFlock::factory ADueFactory::relabelled ADueFactory::paired AEarlyFactory::echoed ALookedFactory::late ATiedFactory::by ZPetFactory::twofold ZPetFactory::hemmed ZPetFactory::summed Tally::bumps Tally::bump_and_read Tally::bumpAndRead Undead::sweep NullMark::mark Quiet::whisper Shoot::create TextOfBool::create ShapeAsked::create Weighed::create Weighed.subject ShelterRead::create Sheltered::shelter ProbeScopes::ranked ProbeScopes::scopeOrPinned ProbeScopes::scopeVisible ProbeScopes::scopeOrLogged ProbeScopes::loud ProbeScopes::scopeUnsized ProbeScopes::scopeOrUnnamed ProbeScopes::scopeNotIn ProbeScopes::scopeOrSize; do
        if php "$root/migration/models.php" --safe "$work/crate/src" "$name" > /dev/null; then echo "$name is not safe" >&2; exit 1; fi
    done
    grep -A3 'Edge.*Reset"' "$out/report.json" | grep -q 'something else sets' || { echo "the property that a state of Reset sets is not told" >&2; exit 1; }
    # What a method does besides its rows is told.
    php "$root/migration/models.php" --safe "$work/crate/src" Chore::forget Chore::hold > "$out/but.json"
    for what in 'from the cache' 'to the log' 'locks the rows'; do grep -q "$what" "$out/but.json" || { echo "nobody tells what it does: $what" >&2; exit 1; }; done
    # A setter that nobody read as one that settles is told, whatever its getter does.
    grep -A3 'Edge.*Halfway"' "$out/report.json" | grep -q 'its mutator may change it again' || { echo "the setter of Halfway is not told" >&2; exit 1; }
    # A model written by hand stays, and nobody answers for it.
    rm -rf "$work/kept"; mkdir -p "$work/kept/models"
    printf '// By hand.\nuse laravel::model::model;\n\n#[model]\npub struct Basket {\n    pub id: i64,\n    pub name: String,\n}\n' > "$work/kept/models/basket.rs"
    # An empty file is one that a run which was stopped left.
    : > "$work/kept/fake.rs"
    php "$root/migration/models.php" "$work/app" "$work/kept" > /dev/null
    grep -q '^// By hand' "$work/kept/models/basket.rs"
    cmp "$work/kept/fake.rs" "$work/crate/src/fake.rs"
    if php "$root/migration/models.php" --safe "$work/kept" Basket::create > /dev/null; then echo "a model written by hand is safe" >&2; exit 1; fi
    # In an app of one connection, what is written names only what is written with it.
    rm -rf "$work/one"; cp -R "$work/app" "$work/one"
    find "$work/one/app/Models" -name '*.php' ! -name Binned.php -delete
    php "$root/migration/models.php" "$work/one" "$work/one/src" > /dev/null
    grep -q 'connections::beside' "$work/one/src/models/binned.rs"
    for module in $(grep -rhoE 'crate::[a-z_]+' "$work/one/src" | sort -u | cut -d: -f3); do
        [[ -e "$work/one/src/$module.rs" || -d "$work/one/src/$module" ]] || { echo "nothing writes $module" >&2; exit 1; }
    done
    # A model that fails leaves out itself alone, and the report and the exit code say so.
    printf '<?php\nnamespace App\\Models;\nclass Broken extends \\Illuminate\\Database\\Eloquent\\Model { public function __construct() { throw new \\LogicException("no"); } }\n' > "$work/app/app/Models/Broken.php"
    if php "$root/migration/models.php" "$work/app" "$work/broken" > /dev/null 2>&1; then echo "a model that fails ended well" >&2; exit 1; fi
    # One that PHP cannot load does too.
    printf '<?php\nnamespace App\\Models;\nclass Broken extends \\Illuminate\\Database\\Eloquent\\Model { public function save(int $other) {} }\n' > "$work/app/app/Models/Broken.php"
    if php "$root/migration/models.php" "$work/app" "$work/unloaded" > /dev/null 2>&1; then echo "a model that does not load ended well" >&2; exit 1; fi
    grep -q 'must be compatible' "$work/unloaded/report.json"
    diff -r -x report.json "$work/broken" "$work/unloaded"
    rm "$work/app/app/Models/Broken.php"
    php -r '[$broken, $report] = array_map(fn($file)=>json_decode(file_get_contents($file), true), array_slice($argv, 1));
        if ($broken["translated"]!==$report["translated"] || !array_filter($broken["left"], fn($one)=>$one["kind"]==="failed" && $one["model"]==="App\\Models\\Broken" && str_contains($one["why"], "LogicException: no"))) exit(1);' "$work/broken/report.json" "$out/report.json"
    echo "models on $driver: $(grep -c '": "' "$out/rust.ended") steps leave the same rows"
done
