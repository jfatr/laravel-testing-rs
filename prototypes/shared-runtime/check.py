#!/usr/bin/env python3
"""check.py LOG [PROGRAMS_AT_ONCE [TESTS_AT_ONCE]]: runs the programs that `cargo test --no-run --message-format=json` wrote to LOG.
Each test of a file of mistakes has to fail, and each other one has to pass."""
import json, re, subprocess, sys
from concurrent.futures import ThreadPoolExecutor
jobs = int(sys.argv[2]) if len(sys.argv) > 2 else 2
threads = int(sys.argv[3]) if len(sys.argv) > 3 else 2
programs = {}
for line in open(sys.argv[1]):
    if line.startswith("{"):
        row = json.loads(line)
        if row.get("executable") and "test" in row["target"]["kind"]:
            programs[row["target"]["name"]] = row["executable"]

def run(item):
    name, path = item
    done = subprocess.run([path, f"--test-threads={threads}"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, errors="replace", timeout=900)
    verdicts = {}
    # The result can come after what the test printed.
    for test, verdict in re.findall(r"^test (\S+) \.\.\. (?:.*?)(ok|FAILED|ignored)$", done.stdout, re.M):
        verdicts[test] = verdict
    broken = re.findall(r"translate again|Uncaught|unknown page|is not installed|threw Error|\(Error\)|\(TypeError\)", done.stdout)
    wrong = [f"{name}: {test} {v}" for test, v in verdicts.items() if v != ("FAILED" if "mistakes" in name + test else "ok")]
    total = sum(map(int, re.findall(r"^running (\d+) tests?$", done.stdout, re.M)))
    if total != len(verdicts): wrong.append(f"{name}: {len(verdicts)} verdicts of {total}")
    if not verdicts: wrong.append(f"{name}: no test ran: {done.stdout[-300:]}")
    if broken: wrong.append(f"{name}: {broken}")
    return verdicts, wrong

with ThreadPoolExecutor(jobs) as pool:
    results = list(pool.map(run, programs.items()))
values = [v for verdicts, _ in results for v in verdicts.values()]
wrong = [w for _, some in results for w in some]
print(f"{len(programs)} programs, {len(values)} tests: {values.count('ok')} pass, {values.count('FAILED')} fail, {len(wrong)} not as expected")
print("\n".join(wrong[:20]))
sys.exit(bool(wrong))
