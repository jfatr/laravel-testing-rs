#!/usr/bin/env bash
# Translates the mobile fixtures and compares them with tests/mobile.rs, which must compile.
#
#   LARAVEL_TEST_TYPESCRIPT=path/to/typescript migration/verify-mobile.sh [--update]
#
# It needs Node and a TypeScript 7.1 or later. Nothing starts a simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
: "${LARAVEL_TEST_TYPESCRIPT:?set it to a TypeScript 7.1 or later}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
cp -R migration/fixtures/mobile/tests "$work/tests"
# Not in the repository as node_modules, which it ignores.
cp -R migration/fixtures/mobile/packages "$work/node_modules"
profile=migration/fixtures/mobile/profile.json

status=0
node migration/mobile.mjs audit "$work/tests" "$work/audit.json" --profile "$profile" || status=$?
test "$status" = 2
status=0
node migration/mobile.mjs batch "$work/tests" "$work/mobile" --profile "$profile" > "$work/log" || status=$?
test "$status" = 2
# A second run refuses to write over the first.
if node migration/mobile.mjs batch "$work/tests" "$work/mobile" --profile "$profile" 2> "$work/log"; then exit 1; fi
grep -q 'already exists' "$work/log"

if [ "${1:-}" = --update ]; then
    cp "$work/mobile.rs" tests/mobile.rs
    cp "$work/mobile.rs.json" tests/mobile.rs.json
fi
diff -u tests/mobile.rs "$work/mobile.rs"
diff -u tests/mobile.rs.json "$work/mobile.rs.json"
cargo clippy --locked --features mobile-lab --test mobile -- -D warnings
# `skip` in the options of a test: cargo must leave it out, not only find the attribute.
cargo test --locked --features mobile-lab --test mobile -- --list --ignored 2> "$work/log" | grep 'it_waits_for_the_bank::' > /dev/null
echo 'mobile fixtures: ok'
