#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
unset SMOKE
mkdir -p results
for i in 1 2 3; do
    bash local.sh
    cp results/stancl.json "results/round-$i.json"
done
python3 summary.py
