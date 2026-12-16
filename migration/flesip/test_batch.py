import fcntl
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from verify import NOTIFICATION_FILES, PAGE_FIXES, page_fix_files
from batch import restrict_sources, retry_files, select_cases, selected_sources
from report import operation_scopes, summarize
from frontend import (build_frontend, check_build, copy_dependencies, frontend_slot,
                      page_routes, start_command, warm_frontend, warm_route)
from run_cases import export_states, http_failures, run_cases


class BatchTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.directory = Path(tmp.name)
        self.file = "tests/Browser/Account/SampleTest.php"
        self.sources = {self.file: "sample"}
        self.cases = {name + "::php": dict(file=self.file, line=4, status="generated", rust=name)
                      for name in ("one", "two", "three")}
        self.compiled = ("test", self.cases, self.sources)
        self.manifest = dict(cases=list(self.cases.values()), sources=self.sources)

    @patch("run_cases.subprocess.run")
    def test_export_diagnostics_only_keep_known_state_counts(self, run):
        for raw, expected in ((b"completed|1\nfailed|2\n", {"completed": 1, "failed": 2}),
                              (b"", {}), (b"other|1\n", None), (b"failed|1|private\n", None)):
            run.return_value.stdout = raw
            self.assertEqual(export_states([], "isolated", {}, self.directory), expected)
        run.side_effect = subprocess.TimeoutExpired("psql", 5)
        self.assertIsNone(export_states([], "isolated", {}, self.directory))

    def test_direct_calls_follow_declarations_without_multiplying_dataset_rows(self):
        self.manifest["cases"].extend([
            dict(file=self.file, line=7, status="review", reason="skip"),
            dict(file=self.file, line=9, status="review", reason="unsupported"),
        ])
        name = "Account/SampleTest.php"
        calls = [dict(owner=owner, receiver="page", method="click")
                 for owner in ("test@4", "test@7", "test@9", "before", "test@42")]
        calls.append(dict(owner="test@4", receiver="object", method="open"))
        inventory = dict(errors={}, files={name: calls}, sources={name: "sample"})
        self.assertEqual(operation_scopes(self.manifest, inventory), {
            "click": dict(generated=1, inactive=1, review=1, helper=1, unmatched=1)})
        self.manifest["cases"].append(dict(file=self.file, status="review"))
        self.assertEqual(operation_scopes(self.manifest, inventory)["click"]["review"], 2)
        inventory["sources"][name] = "changed"
        with self.assertRaisesRegex(ValueError, "Stale Browser"):
            operation_scopes(self.manifest, inventory)

    def report(self, name, outcomes):
        path = self.directory / name
        with path.open("w") as stream:
            for test, status in outcomes.items():
                print(json.dumps(dict(file=self.file, line=4, name=test + "::php",
                                      source_hash="sample", status=status)), file=stream)
        return path

    def test_patched_runs_cannot_change_original_outcomes_or_retries(self):
        original = self.report("original", {"one": "failed", "two": "passed", "three": "timeout"})
        changed = self.report("patched-first", {"one": "passed", "two": "failed"})
        retry = self.report("patched-next", {"one": "failed", "three": "passed"})
        retry.write_text(retry.read_text().replace('"name": "three::php"', '"name": "stale::php"'))
        comparison = {}
        output = self.directory / "failed"
        unresolved = self.directory / "unresolved"
        with self.assertRaisesRegex(ValueError, "requires patched reports"):
            summarize(self.manifest, [original], unresolved_retry=unresolved)
        counts = summarize(self.manifest, [original], failed_retry=output, unresolved_retry=unresolved,
                           patched_reports=[changed, retry], comparison=comparison)
        self.assertEqual(counts["Account"], dict(failed=1, passed=1, timeout=1))
        self.assertEqual(comparison["groups"]["Account"], dict(mixed=1, untested=1))
        self.assertEqual(comparison["excluded"], 1)
        self.assertEqual([json.loads(line)["name"] for line in unresolved.read_text().splitlines()], ["three::php"])
        self.assertEqual(retry_files(unresolved), [self.file])
        self.assertEqual([json.loads(line)["name"] for line in output.read_text().splitlines()],
                         ["one::php", "three::php"])
        with self.assertRaisesRegex(ValueError, "Keep patched"):
            summarize(self.manifest, [original, changed])

    def test_runtime_skips_are_separate_from_failures_and_passes(self):
        for case in self.cases.values():
            case["runtime_skip"] = True
        first = self.report("attempt", {"one": "failed", "two": "passed"})
        second = self.report("skips", {"one": "skipped", "two": "skipped", "three": "skipped"})
        results = summarize(self.manifest, [first, second])
        self.assertEqual(results["Account"], dict(failed=1, passed=1, skipped=1))
        self.cases["three::php"].pop("runtime_skip")
        with self.assertRaisesRegex(ValueError, "Unexpected skip"):
            summarize(self.manifest, [second])
        retry = self.report("retry", {"one": "failed", "two": "skipped"})
        self.assertEqual(list(select_cases(self.compiled, None, retry)[1]), ["one::php"])

    def test_only_local_page_routes(self):
        pages = self.directory / "project/frontend/src/pages"
        (pages / "invoices").mkdir(parents=True)
        (pages / "invoices/index.tsx").touch()
        (pages / "dashboard.tsx").touch()
        case = dict(frontend_routes=["/invoices", "/dashboard", "/unknown", "//dashboard",
                                     "/api/auth", "/invoices/../dashboard", "/dashboard?query"])
        self.assertEqual(list(page_routes(self.directory, case)),
                         ["/invoices", "/dashboard"])

    @patch("frontend.http.client.HTTPConnection")
    def test_warm_frontend(self, request):
        origin = "http://localhost:12345"
        response = request.return_value.getresponse.return_value.__enter__.return_value
        calls = request.return_value.request
        response.status = 200
        warm_frontend(origin, "Reports")
        self.assertEqual([call.args[1] for call in calls.call_args_list],
                         ["/api/auth/csrf", "/auth/login"])
        calls.reset_mock()
        warm_frontend(origin, "Auth")
        self.assertEqual([call.args[1] for call in calls.call_args_list],
                         ["/api/auth/csrf", "/auth/login", "/dashboard"])
        response.status = 500
        with self.assertRaises(RuntimeError):
            warm_frontend(origin, "Auth")

    @patch("frontend.http.client.HTTPConnection")
    def test_protected_route_redirect_is_not_followed(self, connection):
        origin = "http://localhost:12345"
        response = connection.return_value.getresponse.return_value.__enter__.return_value
        response.status = 307
        self.assertEqual(warm_route(origin, "/dashboard"), 307)
        connection.return_value.request.assert_called_once_with("GET", "/dashboard")
        with self.assertRaises(RuntimeError):
            warm_route(origin, "/auth/login")
        with self.assertRaises(ValueError):
            warm_route("https://example.test", "/dashboard")

    def test_frontend_slot_released_after_exception(self):
        path = self.directory / "local-results/browser/frontend.lock"
        with self.assertRaisesRegex(RuntimeError, "setup failed"):
            with frontend_slot(self.directory):
                with path.open("a") as other, self.assertRaises(BlockingIOError):
                    fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)
                raise RuntimeError("setup failed")
        with path.open("a") as other:
            fcntl.flock(other, fcntl.LOCK_EX | fcntl.LOCK_NB)

    def test_workspace_links(self):
        source, project = self.directory / "source", self.directory / "project"
        (source / "packages/shared").mkdir(parents=True)
        (source / "node_modules/next/dist/bin").mkdir(parents=True)
        (source / "node_modules/next/dist/bin/next").touch()
        deps = source / "frontend/node_modules"
        (deps / "@flesip").mkdir(parents=True)
        (deps / "@flesip/shared").symlink_to("../../../packages/shared")
        (deps / "next").symlink_to("../../node_modules/next")
        (project / "frontend").mkdir(parents=True)
        copy_dependencies(source, project)
        self.assertEqual((project / "frontend/node_modules/@flesip/shared").resolve(),
                         (project / "packages/shared").resolve())
        self.assertIn("start", start_command("12345"))
        (deps / "next").unlink()
        (deps / "next").symlink_to(source / "node_modules/next")
        second = self.directory / "second"
        (second / "frontend").mkdir(parents=True)
        with self.assertRaisesRegex(RuntimeError, "outside disposable"):
            copy_dependencies(source, second)

    @patch("frontend.check_build")
    @patch("frontend.subprocess.run")
    def test_build_compiles_missing_secondary_catalog(self, run, check):
        env = {"NEXT_BACKEND_URL": "http://127.0.0.1:23456"}
        for language in ("es", "en"):
            catalog = self.directory / "src/locales" / language / "messages.ts"
            catalog.parent.mkdir(parents=True)
            catalog.touch()
            run.reset_mock()
            build_frontend(self.directory, env)
            self.assertEqual("compile" in run.call_args_list[0].args[0], language == "es")
        catalog.with_suffix(".po").touch()
        os.utime(catalog, (1, 1))
        run.reset_mock()
        build_frontend(self.directory, env)
        self.assertIn("compile", run.call_args_list[0].args[0])
        self.assertEqual(check.call_count, 3)

    @patch("frontend.check_build")
    @patch("frontend.subprocess.run")
    def test_failed_production_build_stops_without_fallback(self, run, check):
        def fail_build(command, **kwargs):
            if "build" in command:
                raise subprocess.CalledProcessError(1, command)

        run.side_effect = fail_build
        with self.assertRaises(subprocess.CalledProcessError):
            build_frontend(self.directory, {"NEXT_BACKEND_URL": "http://127.0.0.1:23456"})
        next_commands = [call.args[0][2:] for call in run.call_args_list
                         if call.args[0][1].endswith("/bin/next")]
        self.assertEqual(next_commands, [["build", "--turbopack"]])
        check.assert_not_called()
        self.assertEqual(start_command("12345")[2:], ["start", "-H", "localhost", "-p", "12345"])

    @patch("frontend.subprocess.run")
    def test_build_uses_current_backend_and_rejects_stale_rewrites(self, run):
        backend = "http://127.0.0.1:23456"
        output = self.directory / ".next"
        (output / "server").mkdir(parents=True)
        (output / "server/compiled.js").touch()
        routes = ["/auth/login", "/dashboard", "/api/auth/[...nextauth]"]
        (output / "server/pages-manifest.json").write_text(json.dumps(dict.fromkeys(routes, "compiled.js")))
        rule = dict(source="/flesip/api/:path*", destination=backend + "/api/:path*")
        (output / "routes-manifest.json").write_text(json.dumps(dict(rewrites=dict(afterFiles=[rule]))))
        build_frontend(self.directory, {"NEXT_BACKEND_URL": backend})
        self.assertEqual([call.args[0][0] for call in run.call_args_list], ["node"] * 4)
        self.assertEqual(run.call_args.args[0][-2:], ["build", "--turbopack"])
        self.assertEqual(run.call_args.kwargs["env"]["NEXT_BACKEND_URL"], backend)
        rule["source"] = "/:nextInternalLocale(es|en)/flesip/api/:path*"
        routes[1] = "/es/dashboard"
        i18n = dict(defaultLocale="es", locales=["es", "en"])
        (output / "routes-manifest.json").write_text(json.dumps(dict(rewrites=dict(afterFiles=[rule]), i18n=i18n)))
        (output / "server/pages-manifest.json").write_text(json.dumps(dict.fromkeys(routes, "compiled.js")))
        check_build(self.directory, backend)
        with self.assertRaisesRegex(RuntimeError, "disposable Laravel"):
            check_build(self.directory, "http://127.0.0.1:9876")
        (output / "server/compiled.js").unlink()
        with self.assertRaisesRegex(RuntimeError, "Missing compiled"):
            check_build(self.directory, backend)

    @patch("run_cases.subprocess.run")
    @patch("run_cases.warm_frontend")
    @patch("run_cases.run_one")
    def test_frontend_recovery(self, run_one, warm, database):
        env = dict(PGPORT="5432", DB_PASSWORD="example", PEST_FRONTEND_URL="http://localhost:3000",
                   FLESIP_FIXTURE_PASSWORD="fixture")
        warm.side_effect = [OSError(), None, None, None]
        run_one.side_effect = [("failed", "navigating to frontend: Timeout(")] * 2 + [("passed", "")]
        restarts = []
        with self.assertRaisesRegex(SystemExit, "2/3"):
            run_cases(self.directory, self.directory / "run", env, self.compiled,
                      restart_frontend=lambda: restarts.append(run_one.call_count))
        self.assertEqual(restarts, [0, 2])
        self.assertEqual(database.call_count, 6)
        report = self.directory / "local-results/browser/run.jsonl"
        self.assertEqual([json.loads(row)["status"] for row in report.read_text().splitlines()],
                         ["failed", "failed", "passed"])

    @patch("run_cases.subprocess.run")
    @patch("run_cases.warm_frontend")
    @patch("run_cases.run_one")
    def test_platform_host_is_scoped_to_the_current_row(self, run_one, warm, database):
        env = dict(PGPORT="5432", DB_PASSWORD="example", PEST_FRONTEND_URL="http://localhost:3000",
                   FLESIP_FIXTURE_PASSWORD="fixture")
        self.cases["two::php"]["platform_host"] = True
        run_one.return_value = ("passed", "")
        hosts = []
        run_cases(self.directory, self.directory / "run", env, self.compiled, select_host=hosts.append)
        self.assertEqual(hosts, [True, False])
        self.assertEqual([call.args[-1].get("FLESIP_PLATFORM_HOST") for call in run_one.call_args_list],
                         [None, "localhost", None])
        self.assertEqual([call.args[-1]["FLESIP_TEST_SOURCE"] for call in run_one.call_args_list],
                         [case["file"] for case in self.cases.values()])
        self.assertNotIn("FLESIP_TEST_SOURCE", env)
        self.assertNotIn("FLESIP_PLATFORM_HOST", env)

    def test_http_diagnostics_use_only_failing_templates_in_the_current_row(self):
        path = self.directory / "http.jsonl"
        self.assertEqual(http_failures(path, 0, 1), [])
        sample = dict(row="2", method="GET", route="api/v2/examples/{item}", status=422,
                      exception=r"App\Exceptions\ExampleException", fields=["ignore"])
        path.write_text(json.dumps(sample) + "\n")
        offset = path.stat().st_size
        with path.open("a") as out:
            out.write('{"row":\n[]\n{"row":"2"}\n')
            for event in (dict(sample, row="1"), sample, dict(sample, status=200), sample,
                          dict(sample, route="/example?name=ignore", exception="ignore value", method="invalid")):
                print(json.dumps(event), file=out)
            out.write('{"row":')
        self.assertEqual(http_failures(path, offset, 2), [
            dict(method="GET", route=sample["route"], status=422, exception="ExampleException", count=2),
            dict(method=None, route=None, status=422, exception=None, count=1),
        ])

    def test_retry_compiles_distinct_sources_and_rejects_filtered_baselines(self):
        retry = self.report("attempt", {"one": "failed", "two": "timeout", "three": "passed"})
        self.assertEqual(retry_files(retry), [self.file])
        previous = self.directory / "suite.json"
        previous.write_text(json.dumps(dict(self.manifest, filtered=True)))
        with self.assertRaisesRegex(RuntimeError, "unfiltered"):
            select_cases(self.compiled, previous, retry)
        with self.assertRaisesRegex(RuntimeError, "No failures"):
            retry_files(self.report("empty", {"two": "passed", "three": "skipped"}))
        with self.assertRaisesRegex(RuntimeError, "Unknown retry status"):
            retry_files(self.report("invalid", {"one": "invalid"}))

    def test_fixture_selection_allows_a_retry_of_only_one_affected_source(self):
        other = "tests/Browser/Account/OtherTest.php"
        allowed = {other, self.file}
        retry = self.report("attempt", {"one": "failed", "two": "passed"})
        self.assertEqual(selected_sources(files=allowed), sorted(allowed))
        self.assertEqual(selected_sources(retry, allowed), [self.file])
        self.assertEqual(selected_sources(), [])
        with self.assertRaisesRegex(RuntimeError, "outside the selected fixture"):
            selected_sources(retry, {other})

    def test_disposable_page_fixes_only_select_their_source_files(self):
        self.assertEqual(page_fix_files([], None), set())
        desk = page_fix_files(["desk-heading"], "Desk")
        self.assertEqual(desk, {"tests/Browser/Desk/DeskHomeTest.php"})
        advisor = page_fix_files(["provider-menu", "notice-search"], "Advisor")
        self.assertEqual(advisor, {"tests/Browser/Advisor/Contacts/CreateContactTest.php",
                                   "tests/Browser/Advisor/Notifications/ListNotificationMessagesTest.php"})
        self.assertEqual(page_fix_files(PAGE_FIXES, ""), desk | advisor)
        with self.assertRaisesRegex(ValueError, "outside the batch"):
            page_fix_files(["desk-heading", "notice-search"], "Advisor")
        with self.assertRaisesRegex(RuntimeError, "outside the selected fixture"):
            restrict_sources(desk, list(advisor))

    def test_notification_fixture_excludes_personal_inbox_and_search(self):
        for name in ("Create", "Delete", "Edit", "View"):
            self.assertIn(f"tests/Browser/Advisor/Notifications/{name}NotificationMessageTest.php", NOTIFICATION_FILES)
        self.assertIn("tests/Browser/Desk/DeskNotificationAudienceFiltersTest.php", NOTIFICATION_FILES)
        self.assertEqual(len(NOTIFICATION_FILES), 5)
        for name in ("NotificationInbox", "ListNotificationMessages"):
            with self.assertRaisesRegex(RuntimeError, "outside the selected fixture"):
                restrict_sources(NOTIFICATION_FILES, [f"tests/Browser/Advisor/Notifications/{name}Test.php"])

    def test_only_files_preserve_fixture_and_retry_boundaries(self):
        other = "tests/Browser/Other/SecondTest.php"
        allowed = {self.file, other}
        self.assertEqual(restrict_sources(allowed, None), allowed)
        self.assertEqual(restrict_sources(None, [self.file, other, other]), allowed)
        self.assertEqual(restrict_sources(allowed, [other]), {other})
        with self.assertRaises(RuntimeError):
            restrict_sources({self.file}, [other])
        with self.assertRaises(RuntimeError):
            restrict_sources(allowed, [])
        with self.assertRaises(RuntimeError):
            selected_sources(self.report("retry", {"one": "failed"}), restrict_sources(allowed, [other]))

    def test_select_union(self):
        previous = self.directory / "suite.json"
        previous.write_text(json.dumps(dict(cases=self.manifest["cases"][:2], sources=self.sources)))
        failure = self.report("attempt", {"one": "timeout", "two": "passed"})
        _, chosen, _ = select_cases(self.compiled, previous, failure)
        self.assertEqual(list(chosen), ["one::php", "three::php"])

    def test_repeated_source_line_and_mixed_result(self):
        first = self.report("first", {"one": "failed", "two": "passed"})
        second = self.report("second", {"one": "passed", "two": "passed"})
        groups = summarize(self.manifest, [first, second])
        self.assertEqual(groups["Account"], dict(mixed=1, passed=1, pending=1))

    def test_navigation_retry_excludes_mixed_and_application_failures(self):
        timeouts = self.report("timeouts", {"one": "failed", "two": "failed", "three": "failed"})
        details = ['visit("http://localhost/") failed on about:blank: Timeout: Timeout 30000ms',
                   "navigating to frontend: Timeout(", "Frontend warmup failed: TimeoutError"]
        timeouts.write_text("".join(json.dumps(dict(json.loads(line), detail=detail)) + "\n"
                                     for line, detail in zip(timeouts.read_text().splitlines(), details)))
        other = self.report("other", {"one": "passed", "two": "failed"})
        retry = self.directory / "navigation.jsonl"
        from collections import Counter
        navigation = Counter()
        groups = summarize(self.manifest, [timeouts, other], navigation_retry=retry, navigation_only=navigation)
        self.assertEqual(navigation, {"Account": 1})
        self.assertEqual(groups["Account"], dict(mixed=1, failed=2))
        self.assertEqual(list(select_cases(self.compiled, retry=retry)[1]), ["three::php"])
        self.assertNotIn("detail", json.loads(retry.read_text()))
        with self.assertRaises(FileExistsError):
            summarize(self.manifest, [timeouts], navigation_retry=retry)

    def test_failed_retry_keeps_dataset_rows_and_excludes_successes_and_other_groups(self):
        first = self.report("first", {"one": "failed", "two": "timeout", "three": "failed"})
        second = self.report("second", {"one": "passed", "three": "failed"})
        other = "tests/Browser/Other/ExampleTest.php"
        self.sources[other] = "sample"
        self.cases["three::php"]["file"] = other
        for path in (first, second):
            rows = [json.loads(line) for line in path.read_text().splitlines()]
            rows[-1]["file"] = other
            path.write_text("".join(json.dumps(row) + "\n" for row in rows))
        retry = self.directory / "failures.jsonl"
        with self.assertRaisesRegex(ValueError, "Unknown Browser group"):
            summarize(self.manifest, [first], failed_retry=retry, retry_group="Missing")
        summary = summarize(self.manifest, [first, second], failed_retry=retry, retry_group="Account")
        self.assertEqual(summary["Other"]["failed"], 1)
        self.assertEqual(list(select_cases(self.compiled, retry=retry)[1]), ["two::php"])
        self.assertEqual(json.loads(retry.read_text())["status"], "timeout")
        with self.assertRaises(FileExistsError):
            summarize(self.manifest, [first], failed_retry=retry)

    def test_retry_rejects_mismatched_line_or_unknown_status(self):
        for field, value in (("line", 42), ("status", "unknown")):
            failure = self.report("attempt", {"one": "failed"})
            row = json.loads(failure.read_text())
            row[field] = value
            failure.write_text(json.dumps(row) + "\n")
            with self.assertRaises(RuntimeError):
                select_cases(self.compiled, retry=failure)

    def test_stale_digest_and_partial_row(self):
        failure = self.report("failure", {"one": "failed"})
        self.sources[self.file] = "changed"
        with self.assertRaises(ValueError):
            summarize(self.manifest, [failure])
        with self.assertRaises(RuntimeError):
            select_cases(self.compiled, retry=failure)
        failure.write_text(failure.read_text().strip())
        with self.assertRaisesRegex(ValueError, "Unfinished"):
            summarize(self.manifest, [failure])


if __name__ == "__main__":
    unittest.main()
