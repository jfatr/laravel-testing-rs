#!/usr/bin/env bash
# Create a disposable compile-time fixture. Requires PHP, Composer, Python 3 and PostgreSQL's tools.
# Usage: bash migration/bench-compile-fixture.sh NEW_DIRECTORY
set -euo pipefail

if [[ $# != 1 ]]; then
    echo "Usage: $0 NEW_DIRECTORY" >&2
    exit 2
fi

here=$(cd "$(dirname "$0")" && pwd)
source=$here/fixtures/rust-backend
mkdir -- "$1"
work=$(cd "$1" && pwd)
cd "$work"
port=$(python3 - <<'PY'
import socket
with socket.socket() as listener:
    listener.bind(("127.0.0.1", 0))
    print(listener.getsockname()[1])
PY
)

initdb -U suite -D postgres -A trust --no-locale -E UTF8 > initdb.log
pg_ctl -D postgres -l postgres.log -o "-h 127.0.0.1 -k '' -p $port" -w start
trap 'pg_ctl -D "$work/postgres" -m fast -w stop' EXIT
export PGHOST=127.0.0.1 PGPORT=$port PGUSER=suite
createdb suite_testing

composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist
cp -R "$source/api" "$source/helpers.rs" .
(
    cd app
    rm -f tests/Feature/*Test.php tests/Unit/*Test.php
    composer remove --dev phpunit/phpunit --no-interaction
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 --no-interaction
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction
    cp -R "$source/app/." .
    rm -f tests/Feature/*Test.php
    cat >> .env <<ENV

DB_CONNECTION=pgsql
DB_HOST=127.0.0.1
DB_PORT=$port
DB_DATABASE=suite_testing
DB_USERNAME=suite
DB_PASSWORD=
ENV
    cp .env .env.testing
    php artisan migrate --force
)
mkdir -p translated

cat > laravel-testing.toml <<'TOML'
root = "app"
tests = "translated"
contexts = "translated/contexts.php"
database = "suite_testing"
workers = 4
codegen = "llvm"

[translate]
helpers = ["tests/Pest.php"]

[template]

[env]
DB_CONNECTION = "pgsql"
CACHE_STORE = "array"
SESSION_DRIVER = "array"
QUEUE_CONNECTION = "sync"
MAIL_MAILER = "array"

[rust]
crate = "api"
helpers = "helpers.rs"
tests = ["tests/Feature"]
TOML

cp -R app browser-app
mkdir -p browser-app/tests/Browser
printf '<?php\n' > browser-app/tests/Pest.php
sed -e 's/^root = "app"$/root = "browser-app"/' \
    -e 's|^helpers = \["tests/Pest.php"\]$|helpers = []|' \
    laravel-testing.toml > browser.toml
printf '\n[browser]\nworkers = 1\n' >> browser.toml

python3 - <<'PY'
from pathlib import Path

for file in range(300):
    lines = ["<?php", "use App\\Models\\User;", ""]
    for case in range(30):
        index = 30 * file + case
        if case % 10 == 0:
            action = (
                "$this->get('/api/accounts')->assertOk(); "
                f"expect({index} + 1)->toBe({index + 1});"
            )
        elif case % 3 == 0:
            email = f"user{index}@example.test"
            action = (
                "$this->assertDatabaseCount('users', 0); "
                f"User::factory()->create(['email' => '{email}']); "
                f"$this->assertDatabaseHas('users', ['email' => '{email}']);"
            )
        else:
            action = (
                f"expect(['name' => 'record{index}', 'total' => {index} + 2])"
                f"->toHaveKey('total', {index + 2});"
            )
        lines.extend([f"it('checks record {index}', function () {{ {action} }});", ""])
    Path(f"app/tests/Feature/Record{file:03}Test.php").write_text("\n".join(lines))
PY

cat > browser-app/tests/Browser/AccountPageTest.php <<'PHP'
<?php

it('shows the count on a new account page', function () {
    visit('/api/accounts')->assertSee('count');
});
PHP

trap - EXIT
printf 'Fixture directory %s\nPostgreSQL port %s\n' "$work" "$port"
printf 'Stop PostgreSQL with pg_ctl -D %q -m fast -w stop\n' "$work/postgres"
