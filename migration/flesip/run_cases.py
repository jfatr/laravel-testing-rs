"""One disposable database and one fresh test process per Browser data row."""

import json
import os
from pathlib import Path
import re
import signal
import subprocess
import time
from frontend import page_routes, warm_frontend


def run_one(executable, name, root, env):
    command = [executable, "--exact", name, "--test-threads=1"]
    with subprocess.Popen(command, cwd=root, env=env, stdout=subprocess.PIPE,
                          stderr=subprocess.STDOUT, start_new_session=True) as test:
        try:
            output, _ = test.communicate(timeout=240)
        except subprocess.TimeoutExpired:
            os.killpg(test.pid, signal.SIGKILL)
            test.communicate()
            return "timeout", ""
        except BaseException:
            if test.poll() is None:
                os.killpg(test.pid, signal.SIGKILL)
            raise
        if test.returncode == 0:
            if b"test result: ok. 1 passed;" not in output:
                raise RuntimeError(f"No passing test for {name}")
            return "passed", ""
        # Retain short diagnostics without copying app output, HTML or login data.
        lines = output.decode(errors="replace").splitlines()
        # libtest has no runtime ignore. The generated wrapper's expect()
        # prints the concrete Rust Skipped error in Debug format. A normal
        # service error is quoted, even if its message contains "Skipped".
        if (test.returncode == 101 and sum("panicked at " in line for line in lines) == 1
                and "test result: FAILED. 0 passed; 1 failed;" in output.decode(errors="replace")):
            for header, reason in zip(lines, lines[1:]):
                if "panicked at " in header and re.fullmatch(r'Pest case: Skipped\("(?:[^"\\]|\\.)*"\)', reason):
                    return "skipped", reason[:220]
        for i, line in enumerate(lines):
            if "panicked at " in line:
                where = line.split("panicked at ", 1)[1][:150]
                reason = lines[i + 1] if i + 1 < len(lines) else ""
                return "failed", where + " " + reason.splitlines()[0][:220] if reason else where
        return "failed", f"exit {test.returncode}"


def prepare_frontend(origin, group, restart, routes):
    try:
        warm_frontend(origin, group, routes)
    except (OSError, RuntimeError):
        if not restart:
            raise
        print("Restarting Next.js after failed warmup", flush=True)
        restart()
        warm_frontend(origin, group, routes)


def navigation_timeout(status, detail):
    return status == "failed" and (
        "navigating to frontend: Timeout(" in detail or
        ('visit("' in detail and "Timeout:" in detail)
    )


def http_failures(path, offset, row):
    """Report failing Laravel route templates, never request URLs or payloads."""
    if not path.exists():
        return []
    counts = {}
    with path.open("rb") as stream:
        stream.seek(offset)
        for line in stream:
            if not line.endswith(b"\n"):
                continue
            # A stopped worker may have left a truncated record. Diagnostics
            # must never replace the actual browser failure or stop the batch.
            try:
                event = json.loads(line)
            except (ValueError, UnicodeError):
                continue
            if (not isinstance(event, dict) or event.get("row") != str(row)
                    or not isinstance(event.get("status"), int) or not 400 <= event["status"] <= 599):
                continue
            route = event.get("route")
            if not isinstance(route, str) or not re.fullmatch(r"[a-zA-Z0-9_{}./-]{1,180}", route.replace("?}", "}")):
                route = None
            method = event.get("method")
            if method not in ("GET", "POST", "PUT", "PATCH", "DELETE", "OPTIONS", "HEAD"):
                method = None
            kind = str(event.get("exception") or "").split("\\")[-1]
            if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]{0,100}", kind):
                kind = None
            key = (method, route, event["status"], kind)
            counts[key] = counts.get(key, 0) + 1
    return [dict(method=m, route=r, status=s, exception=e, count=n)
            for (m, r, s, e), n in counts.items()]


def export_states(pg, database, env, lab):
    """Report only lifecycle counts from the disposable row, never filenames or owner data."""
    query = "select status, count(*) from bulk_exports group by status"
    try:
        result = subprocess.run(["psql", *pg, "-XAt", "-d", database, "-c", query],
                                env=env, cwd=lab, capture_output=True, timeout=5, check=True)
    except (OSError, subprocess.SubprocessError):
        return None
    counts = {}
    for line in result.stdout.splitlines():
        match = re.fullmatch(rb"(pending|parsing|processing|finalizing|completed|failed|cancelled)\|([0-9]{1,10})", line)
        if not match:
            return None
        counts[match[1].decode()] = int(match[2])
    return counts


def run_cases(root, lab, env, compiled, *, patched=False, restart_frontend=None, select_host=None):
    executable, cases, sources = compiled
    report = root / "local-results/browser" / (("patched-" if patched else "") + lab.name + ".jsonl")
    report.parent.mkdir(parents=True, exist_ok=True)
    print(f"Writing {report}", flush=True)
    pg = ["-h", "127.0.0.1", "-U", "tester", "-p", env["PGPORT"]]
    db_env = dict(env, PGPASSWORD=env["DB_PASSWORD"])
    platform = False
    failed = 0
    navigation_failures = 0
    with report.open("x", encoding="utf-8") as log:
        for index, (name, case) in enumerate(cases.items(), 1):
            source = case["file"]
            group = Path(source).parts[2]
            database = f"flesip_row_{index}_testing"
            prefix = f"browser-{index}-"
            row_env = dict(env, FLESIP_TEST_SOURCE=source, DB_DATABASE=database, FLESIP_TEST_GROUP=group, FLESIP_TEST_ROW=str(index),
                           CACHE_PREFIX=prefix, REDIS_PREFIX=prefix)
            requested = case.get("platform_host", False)
            if requested != platform:
                if select_host is None:
                    raise RuntimeError("Missing isolated platform frontend")
                select_host(requested)
                platform = requested
                navigation_failures = 0
            if platform:
                row_env["FLESIP_PLATFORM_HOST"] = "localhost"
            # A stalled server can cascade into navigation timeouts
            # across unrelated rows. Keep every failure in the report.
            if restart_frontend and navigation_failures >= 2:
                print("Restarting Next.js after consecutive navigation timeouts", flush=True)
                restart_frontend()
                navigation_failures = 0
            subprocess.run(["createdb", *pg, "-T", "flesip_testing", database], env=db_env, cwd=lab, check=True)
            http_log = lab / "http.jsonl"
            offset = http_log.stat().st_size if http_log.exists() else 0
            start = time.monotonic()
            try:
                try:
                    prepare_frontend(env["PEST_FRONTEND_URL"], group, restart_frontend,
                                     tuple(page_routes(lab, case)))
                except (OSError, RuntimeError) as error:
                    status, detail = "failed", f"Frontend warmup failed: {type(error).__name__}"
                else:
                    status, detail = run_one(executable, name, root, row_env)
                    if status == "skipped" and not case.get("runtime_skip"):
                        status = "failed"
                exports = None
                if status in ("failed", "timeout") and group in ("Exports", "Reports"):
                    exports = export_states(pg, database, db_env, lab)
            finally:
                subprocess.run(["dropdb", *pg, "--force", database], env=db_env, cwd=lab, check=True)
            elapsed = round(time.monotonic() - start, 2)
            failed += status not in ("passed", "skipped")
            navigation_failures = navigation_failures + 1 if navigation_timeout(status, detail) else 0
            entry = dict(file=source, source_hash=sources[source], line=case["line"], name=name,
                         status=status, seconds=elapsed, detail=detail.replace(env["FLESIP_FIXTURE_PASSWORD"], "***")
                         .replace(env["DB_PASSWORD"], "***"))
            if status in ("failed", "timeout"):
                if exports is not None:
                    entry["bulk_export_states"] = exports
                errors = http_failures(http_log, offset, index)
                if errors:
                    entry["http_errors"] = errors
            print(json.dumps(entry, ensure_ascii=False), file=log, flush=True)
            print(f"[{index}/{len(cases)}] {source}:{case['line']} {status} ({elapsed}s)", flush=True)
    if failed:
        raise SystemExit(f"{failed}/{len(cases)} Browser rows did not pass")
