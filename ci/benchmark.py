"""Measure verified scenarios. A nonzero exit means missing data or regression."""
import argparse
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import time


def measure_pest(rounds):
    manifest = Path("tests/migrated.rs.json")
    names = [entry["rust"] + "::php" for entry in json.loads(manifest.read_text())["cases"]]
    samples = []
    with tempfile.TemporaryDirectory() as work:
        for index in range(rounds):
            report = Path(work) / f"{index}.xml"
            start = time.monotonic()
            subprocess.run(["php", "vendor/bin/pest", "--colors=never",
                            "--fail-on-empty-test-suite", "--log-junit", report],
                           cwd="baseline", check=True, timeout=120,
                           env=dict(os.environ, APP_ENV="testing", BENCH_COPIES="1"))
            samples.append(time.monotonic() - start)
            subprocess.run(["php", "migration/junit.php", manifest, report, "baseline", *names],
                           check=True)
    return {"pest": samples}


def measure_both(rounds):
    with tempfile.TemporaryDirectory() as work:
        report = Path(work) / "report.json"
        env = dict(os.environ, BENCH_COPIES="1")
        for key in ("PHP_BASE_URL", "RUST_BASE_URL", "LARAVEL_TEST_CONFIG"):
            env.pop(key, None)
        subprocess.run(["cargo", "laravel-test", "--suite", "migrated", "--workers", "1",
                        "--backend", "php", "--php-mode", "isolated", "--pest", "baseline",
                        "--repeat", str(rounds), "--report", report], env=env, check=True,
                       timeout=600 + 120 * rounds)
        data = json.loads(report.read_text())
        if data.get("success") is not True:
            raise RuntimeError("Incomplete comparison")
        return {key: [r["seconds"] for r in data["runs"] if r["runner"] == key and r["ok"]]
                for key in ("pest", "rust-runner")}


def check(samples, rounds, budget):
    for runner, times in samples.items():
        if len(times) != rounds or not all(math.isfinite(x) and x > 0 for x in times):
            raise ValueError(f"Incomplete samples for {runner}")
    medians = {k: statistics.median(v) for k, v in samples.items()}
    key = "rust-runner" if "rust-runner" in samples else "pest"
    if budget is not None and (not math.isfinite(budget) or medians[key] > budget):
        raise RuntimeError(f"{key} median {medians[key]:.3f}s exceeds {budget}s")
    return medians


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--pest-only", action="store_true")
    cli.add_argument("--rounds", type=int, default=5)
    cli.add_argument("--max-seconds", type=float)
    cli.add_argument("--output", type=Path, required=True)
    args = cli.parse_args()
    if args.rounds < 3:
        cli.error("Use at least three rounds")
    result = (measure_pest if args.pest_only else measure_both)(args.rounds)
    medians = check(result, args.rounds, args.max_seconds)
    args.output.write_text(json.dumps({"samples": result, "median_s": medians}, indent=2))
    print(medians)
