#!/usr/bin/env bash
# run.sh LABEL LAYOUT COPIES RUNS [CARGO ARGUMENTS]: builds a suite clean and after a change, RUNS times each.
# The environment gives the rest: IN (translated files), WORK, LOG, REPO, CHECK (arguments of check.py: runs the tests), and the settings of Cargo to compare.
# The dependencies are compiled before, once for each set of settings (KEY), and measured apart.
set -euo pipefail
label=$1 layout=$2 copies=$3 runs=$4; shift 4
here=$(cd "$(dirname "$0")" && pwd)
key=${KEY:?a name for the target directory}
dir=$WORK/$label
export CARGO_TARGET_DIR=$WORK/target-$key CARGO_TERM_COLOR=never
python3 "$here/make-suite.py" "$REPO" "$IN" "$dir" "$layout" "$copies" >&2
cd "$dir"
first=$(find tests -name closures_0.rs)
stamp=$WORK/deps-$key-${layout%%:*}.done
size() { du -sm "$CARGO_TARGET_DIR" | cut -f1; }
if [[ ! -e $stamp ]]; then
    mkdir -p "$WORK/aside"; rm -rf "$WORK/aside/tests"; mv tests "$WORK/aside/tests"
    python3 "$here/measure.py" "$LOG" "$label deps" -- cargo "$@" test --no-run ${CARGO_ARGS:-} > "$WORK/$label.log" 2>&1 || { tail -30 "$WORK/$label.log"; exit 1; }
    mv "$WORK/aside/tests" tests
    touch "$stamp"
fi
forget() { cargo "$@" clean -p bench >/dev/null 2>&1; [[ ! -d runtime ]] || cargo "$@" clean -p runtime >/dev/null 2>&1; }
for run in $(seq "$runs"); do
    forget "$@"; before=$(size)
    python3 "$here/measure.py" "$LOG" "$label clean" -- cargo "$@" test --no-run ${CARGO_ARGS:-} > "$WORK/$label.log" 2>&1 || { tail -30 "$WORK/$label.log"; exit 1; }
    echo "{\"label\": \"$label disk\", \"mb\": $(( $(size) - before )), \"deps_mb\": $before}" >> "$LOG"
done
for run in $(seq "$runs"); do
    # Another text in the body of one test.
    python3 - "$first" "$run$RANDOM" <<'P'
import re, sys
path, value = sys.argv[1:]
text = open(path).read()
text = re.sub(r"    let _edit = \d+;\n", "", text)
text = re.sub(r"(    let mut app = services\(&browser\)\?;\n)", rf"\1    let _edit = {value};\n", text, count=1)
open(path, "w").write(text)
P
    python3 "$here/measure.py" "$LOG" "$label change" -- cargo "$@" test --no-run ${CARGO_ARGS:-} > "$WORK/$label.log" 2>&1 || { tail -30 "$WORK/$label.log"; exit 1; }
done
echo "{\"label\": \"$label disk after changes\", \"mb\": $(( $(size) - before ))}" >> "$LOG"
if [[ -n ${CHECK:-} ]]; then
    cargo "$@" test --no-run --message-format=json ${CARGO_ARGS:-} 2>/dev/null > "$WORK/$label.json"
    python3 "$here/check.py" "$WORK/$label.json" ${CHECK} | sed "s/^/$label: /" >> "$WORK/checks.txt" || true
fi
forget "$@"
rm -rf "$dir"
