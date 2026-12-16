"""Summarize actual Browser runs against a combined migration manifest."""

import argparse
import collections
import itertools
import json
from pathlib import Path

from run_cases import navigation_timeout


def summarize(manifest, reports, *, navigation_retry=None, navigation_only=None,
              failed_retry=None, retry_group=None, patched_reports=(), comparison=None, unresolved_retry=None):
    rows = {case["rust"] + "::php": case for case in manifest["cases"] if case["status"] == "generated"}
    if not rows:
        raise ValueError("No generated Browser rows")
    attempts = collections.defaultdict(list)
    other_outcomes = set()
    patched_attempts = collections.defaultdict(list)
    excluded = 0
    for report, patched in itertools.chain(((path, False) for path in reports),
                                           ((path, True) for path in patched_reports)):
        if patched != report.name.startswith("patched-"):
            raise ValueError(f"Keep patched reports separate with --patched: {report}")
        with report.open() as stream:
            for line in stream:
                if not line.endswith("\n"):
                    raise ValueError(f"Unfinished line in {report}")
                entry = json.loads(line)
                name = entry["name"]
                case = rows.get(name)
                if (case is None or case["file"] != entry["file"] or case["line"] != entry["line"]
                        or manifest["sources"][case["file"]] != entry["source_hash"]):
                    if patched:
                        excluded += 1
                        continue
                    raise ValueError(f"Stale result for {name} in {report}")
                if entry["status"] not in ("passed", "failed", "timeout", "skipped"):
                    raise ValueError(f"Unexpected result for {name}")
                if entry["status"] == "skipped" and not case.get("runtime_skip"):
                    raise ValueError(f"Unexpected skip for {name}")
                if patched:
                    patched_attempts[name].append(entry["status"])
                    continue
                attempts[name].append(entry["status"])
                detail = entry.get("detail", "")
                if not (navigation_timeout(entry["status"], detail) or
                        (entry["status"] == "failed" and detail == "Frontend warmup failed: TimeoutError")):
                    other_outcomes.add(name)
    groups = collections.defaultdict(collections.Counter)
    failed = {}
    for name, case in rows.items():
        statuses = [status for status in attempts[name] if status != "skipped"]
        group = Path(case["file"]).parts[2]
        status = "skipped" if attempts[name] else "pending"
        if statuses:
            status = "mixed" if "passed" in statuses and len(set(statuses)) > 1 else statuses[-1]
        groups[group][status] += 1
        if status in ("failed", "timeout"):
            failed[name] = status
    if comparison is not None:
        comparison["excluded"] = excluded
        comparison["groups"] = collections.defaultdict(collections.Counter)
        for name in failed:
            group = Path(rows[name]["file"]).parts[2]
            results = set(patched_attempts[name]) - {"skipped"}
            state = "untested"
            if "passed" in results:
                state = "mixed" if len(results) > 1 else "passed"
            elif results:
                state = "failed"
            comparison["groups"][group][state] += 1
    eligible = [name for name in rows if attempts[name] and name not in other_outcomes]
    if navigation_only is not None:
        navigation_only.update(Path(rows[name]["file"]).parts[2] for name in eligible)
    if retry_group is not None and retry_group not in groups:
        raise ValueError(f"Unknown Browser group {retry_group!r}")
    # Reuse the runner's stable identifiers without copying any browser output.
    # Preserve the original retry set. A patched success only removes a row
    # from the separate list of failures that still need a working diagnosis.
    if unresolved_retry is not None and not patched_reports:
        raise ValueError("An unresolved retry requires patched reports")
    unresolved = (name for name in failed if "passed" not in patched_attempts.get(name, ()))
    for path, selected in ((navigation_retry, eligible), (failed_retry, failed), (unresolved_retry, unresolved)):
        if path is None:
            continue
        with path.open("x", encoding="utf-8") as output:
            for name in selected:
                case = rows[name]
                if retry_group is not None and Path(case["file"]).parts[2] != retry_group:
                    continue
                print(json.dumps(dict(name=name, file=case["file"], line=case["line"], status=failed[name],
                                      source_hash=manifest["sources"][case["file"]])), file=output)
    return dict(sorted(groups.items()))


def render(groups, navigation_only=None):
    columns = ["passed", "mixed", "failed", "timeout", "skipped", "pending"]
    print("| Group | Passed | Mixed | Failed | Timed out | Skipped | Pending |")
    print("|---|---:|---:|---:|---:|---:|---:|")
    totals = sum(groups.values(), collections.Counter())
    for name, counts in [*groups.items(), ("Total", totals)]:
        print("|", name, "|", " | ".join(str(counts[key]) for key in columns), "|")
    print("\nMixed rows passed on some attempts and failed or timed out on others.")
    if totals["skipped"]:
        print("Skipped rows have no completed attempt. A later skip never hides a failure or a pass.")
    if navigation_only is not None:
        print(f"Of {totals['failed']} failed rows, {sum(navigation_only.values())} recorded only navigation "
              "or warmup timeouts. They remain in the failed column.")
    print("Matching source hashes cover the test file only. Shared helpers and runner revisions may differ.")


def render_comparison(comparison):
    print("\n## Isolated changes for rows without a successful original run\n")
    print("These outcomes do not change the original results or retry selection.")
    print(f"Excluded {comparison['excluded']} patched attempts with a different source or row identity.\n")
    print("| Group | Passed | Mixed | Failed or timed out | No comparable run |")
    print("|---|---:|---:|---:|---:|")
    groups = comparison["groups"]
    for name, row in [*sorted(groups.items()), ("Total", sum(groups.values(), collections.Counter()))]:
        print("|", name, "|", " | ".join(str(row[key]) for key in ("passed", "mixed", "failed", "untested")), "|")


def operation_scopes(manifest, inventory):
    """Count syntactic calls once, even when a dataset expands into several rows."""
    if inventory["errors"] or not inventory.get("sources"):
        raise ValueError("Incomplete Browser operation inventory")
    for path, digest in manifest["sources"].items():
        name = Path(path).relative_to("tests/Browser").as_posix()
        if name not in inventory["files"] or inventory["sources"].get(name) != digest:
            raise ValueError(f"Stale Browser operation inventory for {name}")
    scopes = {}
    for case in manifest["cases"]:
        key = case["file"], case.get("line")
        scope = "inactive" if case.get("reason") in ("skip", "todo") else case["status"]
        if scope not in ("generated", "review", "inactive"):
            raise ValueError(f"Unknown declaration status at {key}")
        if scopes.setdefault(key, scope) != scope:
            raise ValueError(f"Ambiguous declaration at {key}")
    counts = collections.defaultdict(collections.Counter)
    for name, calls in inventory["files"].items():
        path = "tests/Browser/" + name
        for call in calls:
            if call["receiver"] not in ("page", "driver", "locator"):
                continue
            scope = "helper"
            if call["owner"].startswith("test@"):
                key = path, int(call["owner"][5:])
                scope = scopes.get(key, scopes.get((path, None), "unmatched"))
            counts[call["method"]][scope] += 1
    return dict(sorted(counts.items()))


def render_operations(counts):
    print("\n## Direct Browser calls by declaration\n")
    print("Each source call counts once. A generated declaration can contain a branch that never ran.")
    print("Helpers include hooks and calls outside a test body. They are counted separately from declarations.\n")
    columns = ["generated", "review", "inactive", "helper", "unmatched"]
    print("| Operation | Generated | In review | Inactive | Helpers | Unmatched |")
    print("|---|---:|---:|---:|---:|---:|")
    for name, row in [*counts.items(), ("Total", sum(counts.values(), collections.Counter()))]:
        print("|", name, "|", " | ".join(str(row[key]) for key in columns), "|")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("reports", type=Path, nargs="+")
    parser.add_argument("--patched", type=Path, nargs="+", help="Compare patched-* reports without changing original results")
    parser.add_argument("--operations", type=Path, help="Include a matching browser-audit.php inventory")
    parser.add_argument("--navigation-retry", type=Path, help="Write a new --retry file for navigation timeouts only")
    parser.add_argument("--failed-retry", type=Path, help="Write failures and timeouts with no successful attempt")
    parser.add_argument("--unresolved-retry", type=Path, help="Write original failures without a matching patched success")
    parser.add_argument("--retry-group", help="Limit the retry file to one Browser directory")
    args = parser.parse_args()
    if args.unresolved_retry and not args.patched:
        parser.error("--unresolved-retry requires --patched")
    if args.retry_group and not (args.navigation_retry or args.failed_retry or args.unresolved_retry):
        parser.error("--retry-group requires a retry file")
    navigation = collections.Counter()
    manifest = json.loads(args.manifest.read_text())
    operations = operation_scopes(manifest, json.loads(args.operations.read_text())) if args.operations else None
    comparison = {} if args.patched else None
    groups = summarize(manifest, args.reports, patched_reports=args.patched or (), comparison=comparison,
                       navigation_retry=args.navigation_retry, navigation_only=navigation,
                       failed_retry=args.failed_retry, retry_group=args.retry_group, unresolved_retry=args.unresolved_retry)
    render(groups, navigation)
    if comparison is not None:
        render_comparison(comparison)
    if operations is not None:
        render_operations(operations)
