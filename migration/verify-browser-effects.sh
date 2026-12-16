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
php migration/browser/migrate.php migration/fixtures/BrowserEffects.php "tests/$suite.rs"
cargo test --locked --test "$suite"
