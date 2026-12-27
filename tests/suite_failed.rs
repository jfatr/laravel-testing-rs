#![cfg(unix)]
//! `suite test --failed` through the binary, with a PHP that prints the results of `RESULTS`.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

/// Takes the first batch, as a pool does. Without RESULTS it stops before that.
const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit 0
[ -n "$RESULTS" ] || exit 1
while [ "${1##*/}" != run.php ]; do shift; done
mkdir "$2/0"
echo "BATCH 0"
echo "$RESULTS"
echo "$RESULTS" | grep -E '^(PASS|SKIP|FAIL) ' > "$2/0.results"
touch "$2/0.time"
case "$RESULTS" in *FAIL*) exit 1 ;; esac
"#;

/// Writes to the path of `-o` a binary that lists the cases of the batch.
const RUSTC: &str = r#"#!/bin/sh
for argument; do case "$argument" in *.rs) source=$argument ;; esac; done
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
cases=$(grep -rhoE '"case_f[0-9]+_[0-9]+"' "$source" "$(dirname "$source")" | tr -d '"' | sort -u)
{ echo '#!/bin/sh'; for case in $cases; do echo "echo '$case: test'"; done; } > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite of one file, tests/Alpha.php, with two cases.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), test);
    write(
        &base.join("translated/Alpha.rs"),
        "pub fn one() -> Result<()> { Ok(()) }\npub fn two() -> Result<()> { Ok(()) }\n",
    );
    write(
        &base.join("translated/manifest.json"),
        &format!(
            r#"{{"tests/Alpha.php": {{"sha256": "{sha256}", "cases": [["one", "one", "none"], ["two", "two", "none"]]}}}}"#
        ),
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
    );
    for (name, script) in [("php", PHP), ("rustc", RUSTC)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

fn suite_test(base: &Path, results: &str, arguments: &[&str]) -> (bool, String) {
    let path = std::env::var("PATH").unwrap();
    let Output {
        status,
        stdout,
        stderr,
    } = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env("RESULTS", results)
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .args(["suite", "test"])
        .args(arguments)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&stdout).to_string() + &String::from_utf8_lossy(&stderr);
    (status.success(), text)
}

#[track_caller]
fn expect((success, text): (bool, String), expected: bool, line: &str) {
    assert!(success == expected && text.contains(line), "{text}");
}

const NOTHING: &str = "No failed case to run again";

#[test]
fn runs_a_failed_case_again_until_it_passes() {
    let dir = project();
    let run = |results: &str, arguments: &[&str]| suite_test(dir.path(), results, arguments);
    expect(
        run("PASS case_f0_0 0.1\nFAIL case_f0_1 0.1", &[]),
        false,
        "1 passed, 0 skipped, 1 failed of 2 cases",
    );
    // Only the failed case runs. A skip does not settle it, neither here nor in a whole run.
    expect(
        run("SKIP case_f0_0 0.1", &["--failed"]),
        true,
        "0 passed, 1 skipped, 0 failed of 1 cases",
    );
    expect(
        run("PASS case_f0_0 0.1\nSKIP case_f0_1 0.1", &[]),
        true,
        "1 passed, 1 skipped, 0 failed of 2 cases",
    );
    expect(
        run("PASS case_f0_0 0.1", &["--failed"]),
        true,
        "1 passed, 0 skipped, 0 failed of 1 cases",
    );
    expect(run("", &["--failed"]), true, NOTHING);
}

#[test]
fn a_skip_settles_a_case_that_never_ran() {
    let dir = project();
    let run = |results: &str, arguments: &[&str]| suite_test(dir.path(), results, arguments);
    expect(run("", &[]), false, "Cases that did not run: 2.");
    expect(
        run("PASS case_f0_0 0.1\nSKIP case_f0_1 0.1", &["--failed"]),
        true,
        "1 passed, 1 skipped, 0 failed of 2 cases",
    );
    expect(run("", &["--failed"]), true, NOTHING);
}

#[test]
fn keeps_the_failed_cases_when_the_report_cannot_be_written() {
    let dir = project();
    let run = |results: &str, arguments: &[&str]| suite_test(dir.path(), results, arguments);
    let (success, _) = run(
        "PASS case_f0_0 0.1\nFAIL case_f0_1 0.1",
        &["--report", "missing/report.json"],
    );
    assert!(!success);
    expect(run("PASS case_f0_0 0.1", &["--failed"]), true, "of 1 cases");
}

#[test]
fn keeps_the_failed_cases_when_the_durations_cannot_be_written() {
    let dir = project();
    let run = |results: &str, arguments: &[&str]| suite_test(dir.path(), results, arguments);
    let (success, text) = run(
        "PASS case_f0_0 0.1\nFAIL case_f0_1 0.1",
        &[
            "--timings",
            "missing/timings.json",
            "--report",
            "report.json",
        ],
    );
    // The results come before the error.
    for line in [
        "1 failed of 2 cases",
        "Failed: tests/Alpha.php: two",
        "missing/timings.json",
    ] {
        assert!(!success && text.contains(line), "{text}");
    }
    assert!(dir.path().join("report.json").is_file());
    expect(run("PASS case_f0_0 0.1", &["--failed"]), true, "of 1 cases");
}

/// The list also has the cases of the files that this run leaves out.
#[test]
fn does_not_replace_a_list_of_failed_cases_that_it_cannot_read() {
    let dir = project();
    let list = dir.path().join(".laravel-test/failed.json");
    write(&dir.path().join("app/tests/Beta.php"), "<?php\n");
    write(&list, r#"{"tests/Beta.php": ["one"]}"#);
    let mode = |mode| std::fs::set_permissions(&list, std::fs::Permissions::from_mode(mode));
    mode(0o000).unwrap();
    let (success, text) = suite_test(
        dir.path(),
        "PASS case_f0_0 0.1\nPASS case_f0_1 0.1",
        &["tests/Alpha.php"],
    );
    mode(0o644).unwrap();
    let kept = std::fs::read_to_string(&list).unwrap();
    assert!(kept.contains("tests/Beta.php"), "{kept}\n{text}");
    assert!(
        !success && text.contains("2 passed") && text.contains("failed.json to start over"),
        "{text}"
    );
}
