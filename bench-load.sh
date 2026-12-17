#!/usr/bin/env bash
# Run only from the testing package. Split Pest cases across files for ParaTest.
set -euo pipefail
cd "$(dirname "$0")"
unset PHP_BASE_URL RUST_BASE_URL BENCH_COPIES
export LARAVEL_TEST_CONFIG=load.toml
suite=generated_load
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
if [[ ${KEEP_LOAD_SUITE:-0} == 1 ]]; then
  php migration/batch.php baseline/tests "$suite" --combined baseline --reuse
else
  php migration/batch.php baseline/tests "$suite" --combined baseline
  files+=("tests/$suite.rs" "tests/$suite.rs.json" "tests/$suite.batch.json")
fi
cargo laravel-test --backend php --pest baseline --suite "$suite" --workers "${1:-4}" --repeat "${2:-3}" --report "${3:-load-report.json}"
