#!/usr/bin/env python3
"""Measure a generated suite serially, alternating between configured revisions."""
import argparse
import csv
import os
from pathlib import Path
import re
import shutil
import statistics
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("--variant", nargs=3, action="append", required=True,
                    metavar=("WORK", "BIN", "REPO"))
parser.add_argument("--repeats", type=int, default=3)
parser.add_argument("--cases", type=int, default=3200)
parser.add_argument("--time", default="/usr/bin/time")
parser.add_argument("--phases", nargs="+", default=["translate", "factories", "models", "php", "data", "rust"],
                    choices=["translate", "factories", "models", "php", "data", "rust"])
parser.add_argument("--logs", type=Path, required=True)
parser.add_argument("--source-app", type=Path,
                    help="use one application for both standalone PHP translators")
parser.add_argument("--already-warm", action="store_true",
                    help="skip the untimed runtime warmups when both fixtures are already warm")
args = parser.parse_args()
args.logs = args.logs.resolve()
args.logs.mkdir(parents=True, exist_ok=True)
paths = [tuple(Path(value).resolve() for value in variant) for variant in args.variant]
shared_work = len({work for work, _, _ in paths}) < len(paths)
variants = [(binary.name if shared_work else work.name, work, binary, repo) for work, binary, repo in paths]
if len({name for name, *_ in variants}) != len(variants):
    parser.error("use distinct work directory names or distinct binary names if sharing a work directory")
if shared_work and args.already_warm:
    parser.error("a shared fixture needs a warmup after switching binaries")

results = []
warmed = {}
env = dict(os.environ, APP_ENV="testing")

def measure(variant, label, directory, command, expected=None, *, timed=True):
    ident = f"{variant}-{label}-{turn}{'' if timed else '-warmup'}"
    log = args.logs / f"{ident}.log"
    meter = args.logs / f"{ident}.time"
    with log.open("w") as output:
        status = subprocess.run(
            [args.time, "-f", "%e,%U,%S,%M", "-o", str(meter), *map(str, command)],
            env=env, cwd=directory, stdout=output, stderr=subprocess.STDOUT, check=False,
        )
    transcript = log.read_text(errors="replace")
    if status.returncode or (expected and not re.search(expected, transcript, re.MULTILINE)):
        raise SystemExit(f"{ident} failed its result check. See {log}")
    seconds, user, system, rss = meter.read_text().strip().split(",")
    if timed:
        row = [variant, label, turn, float(seconds), float(user), float(system), int(rss)]
        results.append(row)
        with (args.logs / "samples.csv").open("a") as output:
            csv.writer(output).writerow(row)
    print(f"{ident} {seconds}s user={user}s sys={system}s maxrss={rss} KiB", flush=True)

def modify(path, content, new):
    if content == new:
        raise ValueError(f"no change to {path}")
    path.write_text(new)

with (args.logs / "samples.csv").open("x") as output:
    csv.writer(output).writerow(["variant", "phase", "turn", "wall_s", "user_s", "sys_s", "max_rss_kib"])

for turn in range(args.repeats):
    ordered = variants if turn % 2 == 0 else list(reversed(variants))
    for variant, directory, binary, repo in ordered:
        suite = [binary, "laravel-test", "suite"]
        for phase in args.phases:
            if phase == "translate":
                # Separate translation state from the suite runs. Clear only this benchmark's cache.
                for path in ("translated-standalone", ".laravel-test/translator", ".laravel-test/translator.index"):
                    location = directory / path
                    if location.is_dir():
                        shutil.rmtree(location)
                    elif location.exists():
                        location.unlink()
                (directory / "translated-standalone").mkdir()
                (directory / ".laravel-test").mkdir(exist_ok=True)
                config = (directory / "laravel-testing.toml").read_text().replace('tests = "translated"', 'tests = "translated-standalone"')
                (directory / "translate-bench.toml").write_text(config)
                command = [*suite, phase, "--jobs", "4", "--config", "translate-bench.toml"]
                measure(variant, "translate-first", directory, command, rf", {args.cases} active cases, 0 incomplete files")
                path = directory / "app/tests/Feature/Records000Test.php"
                content = path.read_text()
                try:
                    modify(path, content, content.replace("serves record 000-0", "serves edited record 000-0", 1))
                    measure(variant, "translate-edited", directory, command, rf", {args.cases} active cases, 0 incomplete files")
                    # An explicitly selected translation, also the path exercised by automatic preparation.
                    measure(variant, "translate-selected", directory, [*command, "tests/Feature/Records000Test.php"], r", 8 active cases, 0 incomplete files")
                finally:
                    path.write_text(content)
            elif phase in ("models", "factories"):
                cold = args.logs / f"{variant}-{phase}-first-{turn}"
                cold.mkdir(exist_ok=False)
                output = cold / "factories.rs" if phase == "factories" else cold
                app = args.source_app.resolve() if args.source_app else directory / "app"
                command = ["php", repo / ("migration/runner/factories.php" if phase == "factories" else "migration/models.php"),
                           app, output]
                measure(variant, f"{phase}-first", directory, command)
                filename = "database/factories/Entry000Factory.php" if phase == "factories" else "app/Models/Entry000.php"
                path = app / filename
                content = path.read_text()
                if phase == "factories":
                    edited = content.replace("'score' => 3", "'score' => 4", 1)
                else:
                    edited = content.replace("    protected $casts", "    protected $hidden = ['score'];\n    protected $casts", 1)
                try:
                    modify(path, content, edited)
                    measure(variant, f"{phase}-edited", directory, command)
                finally:
                    path.write_text(content)
            else:
                if phase == "rust":
                    command = [*suite, "rust", "--workers", "4", "--jobs", "4"]
                    expected = rf"test result: ok\. {args.cases} passed; 0 failed; 0 ignored"
                else:
                    config = "data.toml" if phase == "data" else "laravel-testing.toml"
                    command = [*suite, "test", "--config", config, "--workers", "4", "--jobs", "4",
                               "--seed", "5120", "--output", f"output-{phase}",
                               "--timings", f"timings-{phase}.json", "--report", f"report-{phase}.json"]
                    expected = rf"{args.cases} passed, 0 skipped, 0 failed of {args.cases} cases"
                if phase == "data":
                    # The normal result line comes after the Rust-data counters.
                    expected = r"Factories: [1-9][0-9]* in Rust, [0-9]+ in PHP\. Questions about the rows: [1-9][0-9]* in Rust,[\s\S]*" + expected
                if not args.already_warm and warmed.get((directory, phase)) != binary:
                    measure(variant, phase, directory, command, expected, timed=False)
                    warmed[directory, phase] = binary
                measure(variant, phase, directory, command, expected)

print("variant,phase,wall_s,user_s,sys_s,max_rss_kib")
for key in sorted({tuple(row[:2]) for row in results}):
    samples = [row[3:] for row in results if tuple(row[:2]) == key]
    print(*key, *(statistics.median(column) for column in zip(*samples)), sep=",")
