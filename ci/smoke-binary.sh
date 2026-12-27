#!/usr/bin/env bash
# Run a small Pest suite with a released binary, in a new folder outside any checkout.
# Usage: ci/smoke-binary.sh cargo-laravel-test-TARGET.tar.gz (its .sha256 file next to it)
# It needs PHP 8.4 or later with sqlite, Composer, rustc and rustfmt.
set -euo pipefail
archive=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

(cd "$(dirname "$archive")" && shasum -a 256 -c "$(basename "$archive").sha256")
mkdir "$work/bin"
tar -xzf "$archive" -C "$work/bin" cargo-laravel-test

cd "$work"
composer create-project laravel/laravel:^13 app --no-interaction --prefer-dist --quiet
rm -rf app/tests/Unit/* app/tests/Feature/*
(
    cd app
    composer remove --dev phpunit/phpunit --no-interaction --quiet
    composer config allow-plugins.pestphp/pest-plugin true
    composer require laravel/octane:^2 --no-interaction --quiet
    composer require --dev pestphp/pest:^5 pestphp/pest-plugin-laravel:^5 -W --no-interaction --quiet
)
cat > app/tests/Pest.php <<'PHP'
<?php

uses(Tests\TestCase::class)->in('Feature');
PHP
cat > app/tests/Feature/WelcomeTest.php <<'PHP'
<?php

it('answers the welcome page', function () {
    $this->get('/')->assertStatus(200);
});

it('answers 404 for an unknown page', function () {
    $this->get('/missing')->assertNotFound();
});
PHP
cat > app/tests/Unit/SumTest.php <<'PHP'
<?php

it('adds numbers', function () {
    expect(1 + 2)->toBe(3);
});
PHP
mkdir rust
cat > laravel-testing.toml <<'TOML'
root = "app"
tests = "rust"
contexts = "rust/contexts.php"
database = "smoke_testing"
workers = 2
codegen = "llvm"

[translate]
helpers = ["tests/Pest.php"]

[env]
DB_CONNECTION = "sqlite"
CACHE_STORE = "array"
SESSION_DRIVER = "array"
TOML

suite() { "$work/bin/cargo-laravel-test" suite "$@"; }
suite translate
suite contexts
suite pipeline --output out | tee run.log
# Every case ran, not only the ones of a partial translation.
grep -q '3 passed, 0 skipped, 0 failed of 3 cases' run.log
