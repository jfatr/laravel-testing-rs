#!/usr/bin/env bash
# Run a generated mixed test through the actual macro and isolated PHP router.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
suite="browser_effects_$$"
test ! -e "tests/$suite.rs" && test ! -e "tests/$suite.rs.json"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$suite.rs" "tests/$suite.rs.json"' EXIT
ln -s "$(command -v node)" "$dest/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/package"
export PLAYWRIGHT_DRIVER_PATH="$dest" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export UNIT_BOOTSTRAP="$PWD/migration/fixtures/browser-bootstrap.php"
php migration/migrate.php migration/fixtures/BrowserEffects.php "tests/$suite.rs"
cargo test --locked --test "$suite"
# A delivery for another recipient or notification must never satisfy the check.
LARAVEL_TEST_EFFECTS="$dest/effects.jsonl" php <<'PHP'
<?php
$octaneStream=$reuseSession=true;
require 'migration/unit/adapter.php';
require getenv('UNIT_BOOTSTRAP');
PestRustUnit\browserNotifications();
$recipient=new DemoRecipient;
$file=PestRustUnit\browserNotificationFile();
foreach ([[DemoRecipient::class,"11","DemoNotice"],[DemoRecipient::class,"12","AnotherNotice"],
          ["AnotherRecipient","12","DemoNotice"]] as $record) {
    file_put_contents($file,json_encode($record)."\n",FILE_APPEND);
    try {
        PestRustUnit\browserAssertSentTo($recipient,'DemoNotice');
        throw new RuntimeException('Unexpected notification match');
    } catch (AssertionError $e) {
        if (!str_starts_with($e->getMessage(),'Expected DemoNotice for ')) throw $e;
    }
}
echo "Verified notification recipient key and class isolation\n";
PHP
