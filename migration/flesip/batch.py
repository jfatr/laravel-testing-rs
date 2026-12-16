"""Compile the selected Browser inventory and run each PHP case separately."""

import json
from pathlib import Path
import secrets
import subprocess


def retry_files(retry):
    files = set()
    for line in retry.read_text().splitlines():
        row = json.loads(line)
        if row["status"] in ("passed", "skipped"):
            continue
        if row["status"] not in ("failed", "timeout"):
            raise RuntimeError("Unknown retry status")
        files.add(row["file"])
    if not files:
        raise RuntimeError("No failures in retry report")
    return sorted(files)


def restrict_sources(files, only):
    """Intersect the requested files with the applicable disposable fixture."""
    if only is None:
        return files
    if not only or (files is not None and not set(only).issubset(files)):
        raise RuntimeError("Files outside the selected fixture")
    # batch.php matches these names against discovered test files, and
    # fails if any entry is missing or outside the selected directory.
    return set(only)


def selected_sources(retry=None, files=None):
    if not retry:
        return sorted(files) if files else []
    selected = retry_files(retry)
    if files is not None and not set(selected).issubset(files):
        raise RuntimeError("Retry includes files outside the selected fixture")
    return selected


def compile_cases(root, backend, env, group=None, retry=None, files=None):
    directory = backend / "tests/Browser"
    if group:
        if not group.isidentifier() or not (directory / group).is_dir() or (directory / group).is_symlink():
            raise ValueError(f"Unknown Browser group {group!r}")
        directory /= group
    suite = "flesip_batch_" + secrets.token_hex(6)
    tests = root / "tests"
    manifest = tests / (suite + ".rs.json")
    try:
        command = ["php", "-d", "memory_limit=2G", "migration/batch.php", directory, suite, "--combined", backend]
        selected = selected_sources(retry, files)
        if selected:
            command.extend(["--only-files", json.dumps(selected)])
        job = subprocess.run(command, cwd=root, env=env)
        if job.returncode not in (0, 2):  # 2 means the manifest also lists cases in review.
            job.check_returncode()
        data = json.loads(manifest.read_text())
        cases = {}
        for case in data["cases"]:
            if case["status"] != "generated":
                continue
            name = case["rust"] + "::php"
            if case.get("backend") != "php" or name in cases:
                raise RuntimeError(f"Unexpected Browser case {name}")
            cases[name] = case
        if selected and {case["file"] for case in cases.values()} != set(selected):
            raise RuntimeError("Missing selected files in the compiled manifest")
        if not cases:
            raise RuntimeError("The Browser inventory generated no tests")
        print(f"Compiling {len(cases)} generated rows", flush=True)
        cargo = subprocess.run(["cargo", "test", "--locked", "--test", suite, "--no-run",
                                "--message-format=json-render-diagnostics"], cwd=root, env=env,
                               check=True, text=True, stdout=subprocess.PIPE)
        artifacts = (json.loads(line) for line in cargo.stdout.splitlines())
        executable, = (Path(a["executable"]) for a in artifacts if a["reason"] == "compiler-artifact"
                       and a["target"]["name"] == suite and a.get("executable"))
        listing = subprocess.check_output([executable, "--list"], cwd=root, env=env, text=True)
        found = {line.removesuffix(": test") for line in listing.splitlines() if line.endswith(": test")}
        if found != cases.keys():
            raise RuntimeError(f"Manifest and compiled tests disagree: {sorted(found ^ cases.keys())[:5]}")
        archive = root / "local-results/browser" / manifest.name
        archive.parent.mkdir(parents=True, exist_ok=True)
        with archive.open("xb") as output:
            output.write(manifest.read_bytes())
        print(f"Compiled inventory {archive}", flush=True)
        return executable, cases, data["sources"]
    finally:
        for ext in (".rs", ".rs.json", ".batch.json"):
            (tests / (suite + ext)).unlink(missing_ok=True)

def select_cases(compiled, previous=None, retry=None):
    """Select new rows or failures by stable test name and source digest."""
    executable, cases, sources = compiled
    if not previous and not retry:
        return compiled
    selected = set()
    if previous:
        data = json.loads(previous.read_text())
        if data.get("filtered"):
            raise RuntimeError("Use an unfiltered inventory for --new-since")
        old = {case["rust"] + "::php": data["sources"][case["file"]]
               for case in data["cases"] if case["status"] == "generated"}
        selected.update(name for name, case in cases.items() if old.get(name) != sources[case["file"]])
    if retry:
        for line in retry.read_text().splitlines():
            row = json.loads(line)
            if row["status"] in ("passed", "skipped"):
                continue
            case = cases.get(row["name"])
            if (row["status"] not in ("failed", "timeout") or case is None or
                    case["file"] != row["file"] or case["line"] != row["line"] or
                    sources.get(row["file"]) != row["source_hash"]):
                raise RuntimeError(f"Stale retry entry for {row['file']}:{row['line']}")
            selected.add(row["name"])
    if not selected:
        raise RuntimeError("The selection contains no generated rows")
    return executable, {name: case for name, case in cases.items() if name in selected}, sources
