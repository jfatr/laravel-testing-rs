#!/usr/bin/env bash
# Exercise the packaged CLI from a directory without a translator checkout.
set -euo pipefail
export LARAVEL_TEST_PARSER_AUTOLOAD="${LARAVEL_TEST_PARSER_AUTOLOAD:-$PWD/tenancy/vendor/autoload.php}"
dest=$(mktemp -d)
trap 'rm -rf -- "$dest"' EXIT
cd "$dest"
mkdir tests
cat >tests/SmokeTest.php <<'PHP'
<?php
test('native', function () { expect(2)->toBe(2); });
test('php case', function () { expect(strtoupper('abc'))->toBe('ABC'); });
PHP
cargo laravel-test unit-bench report tests
php -r '$r=json_decode(file_get_contents("report/summary.json"),true,flags:JSON_THROW_ON_ERROR);
exit($r["compiled_cases"]===2 && $r["standalone_ran"]===1 ? 0 : 1);'
first=$(cargo laravel-test unit-build cache tests/SmokeTest.php)
test -x "$first"
test "$first" = "$(cargo laravel-test unit-build cache tests/SmokeTest.php)"
