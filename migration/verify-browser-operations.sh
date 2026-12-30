#!/usr/bin/env bash
# Exercise generated Pest actions and reads against both real browser backends.
set -euo pipefail
cd "$(dirname "$0")/.."
dest=$(mktemp -d)
suite="browser_operations_$$"
# Each invocation has a unique target. Incremental state cannot be reused.
export CARGO_INCREMENTAL=0
test ! -e "tests/$suite.rs" && test ! -e "tests/$suite.rs.json"
trap 'rm -rf -- "$dest"; rm -f -- "tests/$suite.rs" "tests/$suite.rs.json"' EXIT
ln -s "$(command -v node)" "$dest/node"
ln -s "$PWD/baseline/node_modules/playwright-core" "$dest/package"
export PLAYWRIGHT_DRIVER_PATH="$dest" PLAYWRIGHT_SKIP_DRIVER_DOWNLOAD=1
export LARAVEL_TEST_PAGES="$PWD/migration/fixtures/BrowserPanel.php"
export PEST_SCREENSHOTS_DIR="$dest/images"
# The fixture expects what a page says as Pest Browser before 5.3 does, whichever is installed next to the parser.
parser=$(printenv LARAVEL_TEST_PARSER_AUTOLOAD || echo "$PWD/tenancy/vendor/autoload.php")
echo "<?php return require '$parser';" > "$dest/autoload.php"
export LARAVEL_TEST_PARSER_AUTOLOAD="$dest/autoload.php"
php migration/migrate.php migration/fixtures/BrowserOperations.php "tests/$suite.rs"
# Compile the same pure probe classifier outside the generated private module.
sed -n '/^fn browser_text_probe</,/^}/p' migration/browser-ops.rs >> "tests/$suite.rs"
sed -n '/^fn browser_invalid_frontend_path(/,/^}/p' migration/browser-ops.rs >> "tests/$suite.rs"
cat >> "tests/$suite.rs" <<'RUST'
#[test]
fn runtime_frontend_paths_stay_relative() {
    for invalid in ["//other.test/", "http://other.test/", "data:text/plain,value", "/\\x", "/\n/other"] {
        assert!(browser_invalid_frontend_path(invalid));
    }
    for path in ["/", "reports", "details.html?label=chosen", "/a/b?q=1#section"] {
        assert!(!browser_invalid_frontend_path(path));
    }
}

#[test]
fn navigation_retries_only_the_transient_text_probe() {
    assert_eq!(browser_text_probe(Err("ProtocolError: Execution context was destroyed, most likely because of a navigation")), Ok(false));
    assert_eq!(browser_text_probe(Err("Page closed")), Err("Page closed"));
    assert_eq!(browser_text_probe::<&str>(Ok(true)), Ok(true));
}

// Keep the Playwright handle in this process across two runner calls. An
// old tab must reject navigation even while a fresh context is working.
#[tokio::test]
async fn browser_pages_close_at_the_end_of_each_case() {
    check_context_cleanup(false).await;
}

#[tokio::test]
async fn browser_pages_close_before_propagating_a_panic() {
    check_context_cleanup(true).await;
}

async fn check_context_cleanup(fail: bool) {
    use futures_util::FutureExt;
    for php in [false, true] {
        let observed = std::sync::OnceLock::new();
        let visit = async |app: TestApp| {
            let page = app.visit("/").await;
            let tab = page.playwright().clone();
            assert!(!tab.is_closed());
            assert!(observed.set(tab).is_ok());
            if fail {
                std::panic::panic_any("deliberate browser failure");
            }
        };
        let outcome = std::panic::AssertUnwindSafe(async {
            if php {
                laravel_testing::run_php(visit).await;
            } else {
                laravel_testing::run_rust(application, visit).await;
            }
        }).catch_unwind().await;
        if fail {
            assert_eq!(outcome.unwrap_err().downcast_ref::<&str>(), Some(&"deliberate browser failure"));
        } else if let Err(error) = outcome {
            std::panic::resume_unwind(error);
        }
        let old = observed.into_inner().expect("expected an open tab");
        assert!(old.is_closed());
        let next = async |app: TestApp| {
            let current = app.visit("/").await;
            let fresh = current.playwright().clone();
            let previous = old.clone();
            laravel_browser::run(async move {
                fresh.goto("about:blank", None).await.expect("fresh tab must navigate");
                let rejected = tokio::time::timeout(
                    std::time::Duration::from_secs(5),
                    previous.goto("about:blank", None),
                ).await.expect("closed tab should fail promptly");
                assert!(rejected.is_err(), "previous tab accepted navigation");
                assert!(!fresh.is_closed());
            }).await;
        };
        if php {
            laravel_testing::run_php(next).await;
        } else {
            laravel_testing::run_rust(application, next).await;
        }
    }
}

#[laravel_test]
async fn browser_download(app: TestApp) {
    let page = app.visit("/").await;
    let tab = page.playwright().clone();
    laravel_browser::run(async move {
        tab.set_content(r#"<a id="download" href="data:text/plain,report" download="test.txt">Export</a>"#,None).await.unwrap();
    }).await;
    let (name, bytes) = app.download(&page, "#download").await.unwrap();
    assert_eq!(name, "test.txt");
    assert_eq!(bytes, b"report");
}
RUST
php migration/migrate.php migration/fixtures/BrowserContext.php "$dest/context.rs"
tail -n +2 "$dest/context.rs" >> "tests/$suite.rs"
# Give the generated consumer a still-open tab in a controlled regression.
# It must fail specifically because the protocol accepted the navigation.
context_module=$(sed -n 's/^mod \(pest_cases_[a-f0-9]*\) {$/\1/p' "$dest/context.rs")
test -n "$context_module"
if [[ "${LARAVEL_TEST_BROWSER_ENGINE:-}" == direct ]]; then
test "$(grep -c '"engine": "direct"' "$dest/context.rs.json")" -eq 2
cat >> "tests/$suite.rs" <<RUST
#[tokio::test]
#[should_panic(expected = "previous page accepted navigation")]
async fn context_probe_rejects_a_live_previous_tab() {
    laravel_testing::run_php(async |app| {
        let live = laravel_testing::direct::TestApp::new(app);
        let retained = &std::sync::OnceLock::from(live.visit("/").await.playwright().clone());
        laravel_testing::run_php(async |app| {
            $context_module::pest_2_rejects_navigation_on_the_previous_page(app, retained)
                .await.expect("context probe");
        }).await;
    }).await;
}
RUST
else
cat >> "tests/$suite.rs" <<RUST
#[tokio::test]
#[should_panic(expected = "previous page accepted navigation")]
async fn context_probe_rejects_a_live_previous_tab() {
    laravel_testing::run_php(async |app| {
        let page = app.visit("/").await;
        let retained = std::sync::OnceLock::from(page.playwright().clone());
        $context_module::pest_2_rejects_navigation_on_the_previous_page(app, &retained)
            .await.expect("context probe");
    }).await;
}
RUST
fi
export LARAVEL_TEST_BROWSER_HELPERS="$PWD/migration/fixtures/BrowserHelpers.php"
php migration/migrate.php migration/fixtures/BrowserEnumTest.php "$dest/enum.rs"
tail -n +2 "$dest/enum.rs" >> "tests/$suite.rs"
UNIT_BOOTSTRAP="$PWD/migration/fixtures/browser-enum.php" cargo test --locked --test "$suite"
python3 -B - "$PEST_SCREENSHOTS_DIR" <<'PYTHON'
from pathlib import Path
import struct
import sys

for name, height in (("browser-operations", 960), ("browser-viewport", 580)):
    images = sorted(Path(sys.argv[1]).glob(name + "*.png"))
    if len(images) != 2:
        raise RuntimeError(f"Expected both browser captures for {name}")
    for path in images:
        with path.open("rb") as stream:
            header = stream.read(24)
        if header[12:16] != b"IHDR" or struct.unpack(">II", header[16:24]) != (860, height):
            raise RuntimeError(f"Expected a CSS-pixel screenshot of 860 x {height} for {path.name}")
print("Verified CSS-pixel page and viewport screenshots with device scale 2")
PYTHON
test -s "$PEST_SCREENSHOTS_DIR/box.png"
test ! -e "$PEST_SCREENSHOTS_DIR/missing-failure.png"
test ! -e "$PEST_SCREENSHOTS_DIR/missing-editor.png"
test ! -e "$PEST_SCREENSHOTS_DIR/missing-state.png"
# Run the same row again with the runtime guard enabled. libtest cannot
# dynamically ignore it, so also verify the batch driver's classification.
cargo test --locked --test "$suite" --no-run --message-format=json-render-diagnostics >"$dest/build.jsonl"
UNIT_BOOTSTRAP="$PWD/migration/fixtures/browser-enum.php" BROWSER_FIXTURE_PAUSED=1 \
    python3 -B - "$suite" "$dest" <<'PY'
import json, os, sys
from pathlib import Path
sys.path.insert(0, "migration")
from run_one import run_one

suite, dest = sys.argv[1], Path(sys.argv[2])
artifacts = map(json.loads, (dest / "build.jsonl").read_text().splitlines())
exe, = [a["executable"] for a in artifacts if a["reason"] == "compiler-artifact"
        and a["target"]["name"] == suite and a.get("executable")]
manifest = json.loads((dest / "enum.rs.json").read_text())
case, = [c for c in manifest["cases"] if c.get("runtime_skip")]
result = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if result != ("skipped", 'Pest case: Skipped("Fixture requested a pause")'):
    raise RuntimeError(result)
print("Verified runtime skip after a Chromium observation")
case, = [c for c in manifest["cases"] if "reports_service_exceptions_without_payloads" in c["rust"]]
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if (status != "failed" or "ServiceException at PHP binding " not in reason
        or not reason.endswith("(RuntimeException)") or "private fixture detail" in reason or "Text([" in reason):
    raise RuntimeError("Unexpected PHP exception summary")
print("Verified batch diagnostics report the PHP class and binding without exception data")
for impact, rule in [("critical","button-name"), ("serious","tabindex"), ("moderate","heading-order"), ("minor","empty-heading")]:
    case, = [c for c in manifest["cases"] if "reports_" + impact + "_accessibility" in c["rust"]]
    status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
    if status != "failed" or f"[{impact}] {rule}" not in reason:
        raise RuntimeError((status, reason))
print("Verified four axe impact thresholds in Chromium")
missing = dict(os.environ, PEST_BROWSER_AXE_PATH=str(dest / "missing-axe.js"))
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), missing)
if status != "failed" or "Cannot load Pest Browser axe" not in reason:
    raise RuntimeError((status, reason))
print("Verified a missing axe script fails the accessibility check")
case, = [c for c in manifest["cases"] if "rejects_a_non_frame" in c["rust"]]
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if status != "failed" or "expected an iframe" not in reason:
    raise RuntimeError((status, reason))
print("Verified a non-frame target cannot fall through to the parent document")
for label, detail in [("observes_direct_console_logs", "unexpected console.log"),
                      ("observes_script_errors", "unexpected JavaScript error")]:
    case, = [c for c in manifest["cases"] if label in c["rust"]]
    status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
    if status != "failed" or detail not in reason:
        raise RuntimeError((status, reason))
print("Verified console and JavaScript failures in the current document")
case, = [c for c in manifest["cases"] if "reports_the_bound_disabled_button" in c["rust"]]
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if status != "failed" or "[#checkout] still disabled after 1 s." not in reason:
    raise RuntimeError((status, reason))
print("Verified live enabled-state selector and rounded timeout in Chromium")
for label, fragments in [
    ("reports_the_final_text", ["Missing Done in #stage after 0.2 s (read: Waiting)."]),
    ("reports_the_current_route", ["Missing /finished after 0.2 s (URL: http", "/pending)."]),
]:
    case, = [c for c in manifest["cases"] if label in c["rust"]]
    status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
    if status != "failed" or not all(part in reason for part in fragments):
        raise RuntimeError((status, reason))
print("Verified the final URL and text on containment timeouts in Chromium")
case, = [c for c in manifest["cases"] if "reports_the_requested_menu_option" in c["rust"]]
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if status != "failed" or "Menu #toggle missing #choice after 2 attempts" not in reason:
    raise RuntimeError((status, reason))
print("Verified retry exhaustion with the live menu selector in Chromium")
case, = [c for c in manifest["cases"] if "reports_a_formatted_failure" in c["rust"]]
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if status != "failed" or "Missing exact option Pick for #portal" not in reason:
    raise RuntimeError((status, reason))
print("Verified formatted menu diagnostics in Chromium")
options = [c for c in manifest["cases"] if "reports_visible_options" in c["rust"]]
for case, seen in zip(options, ("closed", "Different"), strict=True):
    status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
    if status != "failed" or f"Missing Ready after 0 s, saw {seen}" not in reason:
        raise RuntimeError((status, reason))
print("Verified absent and unexpected options in Chromium")
for label in ("requires_a_nonempty_subset", "rejects_a_single_unexpected_choice"):
    case, = [c for c in manifest["cases"] if label in c["rust"]]
    status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
    if status != "failed" or "unexpected script values at PHP line" not in reason:
        raise RuntimeError((status, reason))
print("Verified empty and unexpected script results in Chromium")
case, = [c for c in manifest["cases"] if "prioritizes_the_expected_toast" in c["rust"]]
images = Path(os.environ["PEST_SCREENSHOTS_DIR"])
rejection, timeout = images / "toast-rejection.png", images / "toast-timeout.png"
if rejection.exists() or timeout.exists():
    raise RuntimeError("Successful toast should not capture a screenshot")
status, reason = run_one(exe, case["rust"] + "::php", Path.cwd(), os.environ)
if status != "failed" or "Rejected [Denied] instead of #toast" not in reason:
    raise RuntimeError((status, reason))
if timeout.exists() or not rejection.stat().st_size:
    raise RuntimeError("Expected only the rejection screenshot")
print("Verified early rejection text and screenshot in Chromium")
PY
