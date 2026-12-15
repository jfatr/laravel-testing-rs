#!/usr/bin/env bash
# Run only from the testing package. Split Pest cases across files for ParaTest.
set -euo pipefail
cd "$(dirname "$0")"
unset PHP_BASE_URL RUST_BASE_URL BENCH_COPIES
export LARAVEL_TEST_CONFIG=load.toml
files=()
cleanup() {
  for f in "${files[@]}"; do rm -f -- "$f"; done
}
trap cleanup EXIT
for i in {2..10}; do
  f="baseline/tests/Copy${i}Test.php"
  (set -C; cat baseline/tests/ParityTest.php > "$f")
  files+=("$f")
done
cargo laravel-test --backend php --pest baseline --workers "${1:-4}" --repeat "${2:-3}" --report "${3:-load-report.json}"
