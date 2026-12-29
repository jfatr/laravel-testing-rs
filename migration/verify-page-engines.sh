#!/usr/bin/env bash
# The pages that PHP holds, on Node with Playwright and on the direct engine: the same calls, and each answer
# has to be the same. Then what a host has to survive: a case that ends in a step, several at once, and a
# browser that stops.
set -euo pipefail
cd "$(dirname "$0")/.."
NODE_PATH=$(printenv NODE_PATH || true)
export NODE_PATH="$PWD/baseline/node_modules:$NODE_PATH"
node -e 'require("playwright")'
cargo build --quiet --locked --example page-host
cargo test --quiet --locked --test page_engines -- --ignored --nocapture
