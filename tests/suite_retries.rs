#![cfg(unix)]
//! `suite test --retries` and `--shard` through the binary, with a PHP that prints what each run of
//! `RESULTS`, separated by `|`, says.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Takes the first batch, as a pool does. A run without results stops before that.
const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit 0
while [ "${1##*/}" != run.php ]; do shift; done
echo run >> "$HOME/runs"
results=$(echo "$RESULTS" | tr '|' '\n' | sed -n "$(wc -l < "$HOME/runs")p" | tr ';' '\n')
[ -n "$results" ] || exit 1
mkdir "$2/0"
echo "BATCH 0"
echo "$results"
case "$results" in *NOISE*) echo "PASS case_f1_0 0.1" ;; esac
echo "$results" | grep -E '^(PASS|SKIP|FAIL) ' > "$2/0.results"
touch "$2/0.time"
case "$results" in *BROKEN*) touch "$2/0.time.broken"; exit 1 ;; esac
case "$results" in *FAIL*) exit 1 ;; esac
"#;

/// Writes to the path of `-o` a binary that lists the cases of the batch.
const RUSTC: &str = r#"#!/bin/sh
for argument; do case "$argument" in *.rs) source=$argument ;; esac; done
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
cases=$(grep -rhoE '"case_f[0-9]+_[0-9]+"' "$source" "$(dirname "$source")" | tr -d '"' | sort -u)
[ "${source##*/}" = tests.rs ] && [ "$(echo $cases | wc -w)" -eq "$BREAKS_WITH" ] && exit 1
{ echo '#!/bin/sh'; for case in $cases; do echo "echo '$case: test'"; done; } > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite: tests/Alpha.php with two cases, tests/Beta.php with one.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    let mut rows = Vec::new();
    for (file, cases) in [("Alpha", vec!["one", "two"]), ("Beta", vec!["three"])] {
        write(&base.join(format!("app/tests/{file}.php")), test);
        let functions = cases
            .iter()
            .map(|case| format!("pub fn {case}() -> Result<()> {{ Ok(()) }}\n"));
        write(
            &base.join(format!("translated/{file}.rs")),
            &functions.collect::<String>(),
        );
        let cases: Vec<_> = cases.iter().map(|case| [case, case, &"none"]).collect();
        rows.push((
            format!("tests/{file}.php"),
            serde_json::json!({"sha256": sha256, "cases": cases}),
        ));
    }
    let manifest: serde_json::Map<_, _> = rows.into_iter().collect();
    write(
        &base.join("translated/manifest.json"),
        &serde_json::to_string(&manifest).unwrap(),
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

/// Whether the command ended well, its output, and how many times it ran the suite.
fn suite_test(results: &str, arguments: &[&str]) -> (bool, String, usize, tempfile::TempDir) {
    let dir = project();
    let (success, text, runs) = suite_in(dir.path(), results, arguments, 99);
    (success, text, runs, dir)
}

/// The same in a project. `rustc` fails for a batch of `breaks` cases.
fn suite_in(dir: &Path, results: &str, arguments: &[&str], breaks: usize) -> (bool, String, usize) {
    command_in(dir, "test", results, arguments, breaks)
}

/// The same with another command than `suite test`.
fn command_in(
    dir: &Path,
    phase: &str,
    results: &str,
    arguments: &[&str],
    breaks: usize,
) -> (bool, String, usize) {
    let path = std::env::var("PATH").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(dir)
        .env("PATH", format!("{}:{path}", dir.join("bin").display()))
        .env("HOME", dir)
        .env("RESULTS", results)
        .env("BREAKS_WITH", breaks.to_string())
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .env_remove("GITHUB_STEP_SUMMARY")
        .args(["suite", phase])
        .args(arguments)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let runs = std::fs::read_to_string(dir.join("runs")).unwrap_or_default();
    (output.status.success(), text, runs.lines().count())
}

const ONE_FAILS: &str = "PASS case_f0_0 0.1;FAIL case_f0_1 0.1;PASS case_f1_0 0.1";

#[test]
fn a_case_that_passes_when_it_runs_again_is_flaky() {
    let results = format!("{ONE_FAILS}|FAIL case_f0_0 0.1|PASS case_f0_0 0.1");
    let (success, text, runs, dir) =
        suite_test(&results, &["--retries", "3", "--report", "report.json"]);
    assert!(success && runs == 3, "{text}");
    assert!(
        text.contains("FLAKY, failed and then passed: 1\n- tests/Alpha.php: two (retry 2)"),
        "{text}"
    );
    let report = std::fs::read(dir.path().join("report.json")).unwrap();
    let report: serde_json::Value = serde_json::from_slice(&report).unwrap();
    assert_eq!(
        (&report["passed"], &report["success"]),
        (&3.into(), &true.into())
    );
    assert_eq!(report["failed"], serde_json::json!([]));
    assert_eq!(
        report["flaky"],
        serde_json::json!([{"test": "tests/Alpha.php: two", "retry": 2}])
    );
}

#[test]
fn a_run_fails_without_a_pass() {
    let again = "|FAIL case_f0_0 0.1";
    let (success, text, runs, _dir) = suite_test(&format!("{ONE_FAILS}{again}"), &[]);
    assert!(!success && runs == 1 && !text.contains("again"), "{text}");
    let (success, text, runs, _dir) =
        suite_test(&format!("{ONE_FAILS}{again}"), &["--retries", "1"]);
    assert!(!success && runs == 2, "{text}");
    assert!(
        text.contains("Cases that did not pass in any retry: 1"),
        "{text}"
    );
    // A skip is not a pass.
    let results = format!("{ONE_FAILS}|SKIP case_f0_0 0.1");
    let (success, text, ..) = suite_test(&results, &["--retries", "1"]);
    assert!(!success && !text.contains("FLAKY"), "{text}");
}

#[test]
fn a_run_that_broke_does_not_run_again() {
    // The case of Beta has no result.
    let results = "PASS case_f0_0 0.1;FAIL case_f0_1 0.1|PASS case_f0_0 0.1";
    let (success, text, runs, _dir) = suite_test(results, &["--retries", "2"]);
    assert!(!success && runs == 1, "{text}");
}

#[test]
fn the_parts_have_each_file_once() {
    let (success, text, ..) =
        suite_test("PASS case_f0_0 0.1;PASS case_f0_1 0.1", &["--shard", "1/2"]);
    assert!(success && text.contains("tests/Alpha.php: one"), "{text}");
    assert!(text.contains("Part 1 of 2: 1 test files."), "{text}");
    let (success, text, ..) = suite_test("PASS case_f0_0 0.1", &["--shard", "2/2"]);
    assert!(success && text.contains("tests/Beta.php: three"), "{text}");
    let (success, text, runs, _dir) = suite_test("", &["--shard", "3/3"]);
    assert!(success && runs == 0, "{text}");
    assert!(
        text.contains("there are more parts than test files"),
        "{text}"
    );
}

#[test]
fn a_retry_that_broke_fails_the_command() {
    let results = format!("{ONE_FAILS}|PASS case_f0_0 0.1;BROKEN");
    let arguments = ["--retries", "1", "--report", "report.json"];
    let (success, text, runs, dir) = suite_test(&results, &arguments);
    assert!(!success && runs == 2 && text.contains("FLAKY"), "{text}");
    assert_eq!(report(dir.path())["success"], false);
}

#[test]
fn an_error_in_a_retry_keeps_what_the_others_found() {
    let dir = project();
    let results = "FAIL case_f0_0 0.1;FAIL case_f0_1 0.1;PASS case_f1_0 0.1\
        |PASS case_f0_0 0.1;FAIL case_f0_1 0.1";
    let arguments = ["--retries", "3", "--report", "report.json"];
    let (success, text, _) = suite_in(dir.path(), results, &arguments, 1);
    assert!(!success && text.contains("rustc failed"), "{text}");
    assert!(text.contains("- tests/Alpha.php: one (retry 1)"), "{text}");
    let report = report(dir.path());
    assert_eq!(
        report["failed"],
        serde_json::json!(["tests/Alpha.php: two"])
    );
    assert_eq!(report["success"], false);
}

#[test]
fn two_cases_with_one_name_pass_only_together() {
    let dir = project();
    let path = dir.path().join("translated/manifest.json");
    let manifest = std::fs::read_to_string(&path).unwrap();
    let same = manifest.replace(r#"["two","two""#, r#"["two","one""#);
    assert_ne!(manifest, same);
    std::fs::write(&path, same).unwrap();
    let results = format!("{ONE_FAILS}|PASS case_f0_0 0.1;FAIL case_f0_1 0.1");
    let (success, text, _) = suite_in(dir.path(), &results, &["--retries", "1"], 99);
    assert!(!success && !text.contains("FLAKY"), "{text}");
    // The one that failed is skipped, and the other passes.
    std::fs::remove_file(dir.path().join("runs")).unwrap();
    let results = format!("{ONE_FAILS}|PASS case_f0_0 0.1;SKIP case_f0_1 0.1");
    let (success, text, _) = suite_in(dir.path(), &results, &["--retries", "1"], 99);
    assert!(!success && !text.contains("FLAKY"), "{text}");
}

#[test]
fn a_retry_leaves_the_build_of_the_whole_selection() {
    let arguments = ["tests/Alpha.php", "--output", "out", "--retries", "1"];
    let (success, text, _, dir) = suite_test(
        "PASS case_f0_0 0.1;FAIL case_f0_1 0.1|PASS case_f0_0 0.1",
        &arguments,
    );
    assert!(success, "{text}");
    // Both builds have a batch with this name.
    let cases = |folder: &str| {
        let found = Command::new("grep")
            .args(["-rhc", "echo 'case_"])
            .arg(dir.path().join(folder))
            .output()
            .unwrap();
        let text = String::from_utf8(found.stdout).unwrap();
        text.lines().map(|n| n.parse::<usize>().unwrap()).max()
    };
    assert_eq!(cases("out/only--1"), Some(2), "{text}");
    assert_eq!(cases("out/retry/only--1"), Some(1), "{text}");
}

#[test]
fn a_part_only_reads_the_durations_that_made_it() {
    let dir = project();
    let timings = r#"{"tests/Alpha.php":{"one":100,"two":100},"tests/Beta.php":{"three":900}}"#;
    let path = dir.path().join("timings.json");
    std::fs::write(&path, timings).unwrap();
    let arguments = [
        "--shard",
        "1/2",
        "--timings",
        "timings.json",
        "--report",
        "report.json",
    ];
    let (success, text, _) = suite_in(dir.path(), "PASS case_f0_0 0.1", &arguments, 99);
    assert!(success && text.contains("tests/Beta.php: three"), "{text}");
    assert_eq!(std::fs::read_to_string(&path).unwrap(), timings);
    let split = report(dir.path())["shard"]["split"].clone();
    assert!(
        text.contains(&format!("of this split: {}", split.as_str().unwrap())),
        "{text}"
    );
    // The other part prints the same.
    std::fs::remove_file(dir.path().join("runs")).unwrap();
    let arguments = ["--shard", "2/2", "--timings", "timings.json"];
    let (success, text, _) = suite_in(
        dir.path(),
        "PASS case_f0_0 0.1;PASS case_f0_1 0.1",
        &arguments,
        99,
    );
    assert!(success && text.contains(split.as_str().unwrap()), "{text}");
    let (success, text, runs, _dir) = suite_test("", &["--shard", "1/2", "--tia"]);
    assert!(!success && runs == 0, "{text}");
    assert!(text.contains("--shard does not go with --tia"), "{text}");
}

#[test]
fn a_part_without_translated_tests_has_nothing_to_run() {
    let dir = project();
    let path = dir.path().join("translated/manifest.json");
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    manifest["tests/Beta.php"]["cases"] = serde_json::json!([]);
    manifest["tests/Beta.php"]["review"] =
        serde_json::json!([{"name": "three", "line": 2, "reason": "eval"}]);
    std::fs::write(&path, manifest.to_string()).unwrap();
    let arguments = ["--shard", "2/2", "--report", "report.json"];
    let (success, text, runs) = suite_in(dir.path(), "", &arguments, 99);
    assert!(success && runs == 0, "{text}");
    assert!(text.contains("tests/Beta.php:2: eval"), "{text}");
    let found = report(dir.path());
    assert_eq!(found["expected"], 0);
    let split = found["shard"]["split"].as_str().unwrap();
    assert!(text.contains(split), "{text}");
    // `pipeline` does not translate: no part ends well when a test changed or is new.
    let parts = |expected: &str| {
        for part in ["1/2", "2/2"] {
            let arguments = ["--output", "out", "--shard", part];
            let (success, text, runs) = command_in(dir.path(), "pipeline", "", &arguments, 99);
            assert!(!success && runs == 0, "{text}");
            assert!(text.contains(expected), "{text}");
        }
    };
    let beta = dir.path().join("app/tests/Beta.php");
    let before = std::fs::read(&beta).unwrap();
    std::fs::write(&beta, "<?php // changed\n").unwrap();
    parts("Stale translation of tests/Beta.php");
    std::fs::write(&beta, before).unwrap();
    write(&dir.path().join("app/tests/GammaTest.php"), "<?php\n");
    parts("Not translated: tests/GammaTest.php");
}

#[test]
fn a_selection_without_tests_fails_in_every_part() {
    let dir = project();
    std::fs::create_dir_all(dir.path().join("app/tests/Empty")).unwrap();
    for part in ["1/2", "2/2"] {
        let arguments = ["tests/Empty", "--output", "out", "--shard", part];
        let (success, text, runs) = command_in(dir.path(), "pipeline", "", &arguments, 99);
        assert!(!success && runs == 0, "{text}");
        assert!(text.contains("No test matches tests/Empty"), "{text}");
    }
}

#[test]
fn a_part_does_not_check_what_phpunit_leaves_out() {
    let dir = project();
    let config = dir.path().join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap();
    std::fs::write(&config, format!("{text}contexts = \"contexts.json\"\n")).unwrap();
    write(&dir.path().join("contexts.json"), "{}");
    write(
        &dir.path().join("feature-excluded.json"),
        r#"{"tests/Beta.php":["three"]}"#,
    );
    write(&dir.path().join("app/tests/Beta.php"), "<?php // changed\n");
    let results = "PASS case_f0_0 0.1;PASS case_f0_1 0.1";
    let arguments = ["--output", "out", "--shard", "1/1"];
    let (success, text, _) = command_in(dir.path(), "pipeline", results, &arguments, 99);
    assert!(success, "{text}");
}

#[test]
fn a_build_that_failed_leaves_nothing_to_run() {
    let dir = project();
    let command = |phase: &str, breaks| {
        let arguments = ["tests/Alpha.php", "--output", "out"];
        command_in(
            dir.path(),
            phase,
            "PASS case_f0_0 0.1;PASS case_f0_1 0.1",
            &arguments,
            breaks,
        )
    };
    assert!(command("build", 99).0);
    let binary = dir.path().join("out/only--1/run");
    assert!(binary.is_file());
    let code = dir.path().join("translated/Alpha.rs");
    let text = std::fs::read_to_string(&code).unwrap();
    std::fs::write(&code, format!("{text}// changed\n")).unwrap();
    // Without another build, the old one is not this one's.
    let (success, text, runs) = command("run", 99);
    assert!(!success && runs == 0, "{text}");
    assert!(text.contains("was built from other tests"), "{text}");
    assert!(!command("build", 2).0);
    assert!(!binary.exists());
}

#[test]
fn a_part_does_not_run_the_build_of_another() {
    let dir = project();
    let command = |phase: &str, part: &str, results: &str| {
        let arguments = ["--output", "out", "--shard", part];
        command_in(dir.path(), phase, results, &arguments, 99)
    };
    let (success, text, _) = command("build", "1/2", "");
    assert!(success, "{text}");
    let (success, text, runs) = command("run", "2/2", "PASS case_f0_0 0.1");
    assert!(!success && runs == 0, "{text}");
    assert!(text.contains("was built from other tests"), "{text}");
    let (success, text, _) = command("run", "1/2", "PASS case_f0_0 0.1;PASS case_f0_1 0.1");
    assert!(success, "{text}");
}

fn report(dir: &Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(dir.join("report.json")).unwrap()).unwrap()
}

#[test]
fn another_case_cannot_fill_a_gap_in_the_results() {
    for results in [
        "PASS case_f0_0 0.1;SKIP case_f0_1 0.1;PASS case_f9_0 0.1",
        "PASS case_f0_0 0.1;FAIL case_f0_1 0.1;FAIL case_f0_1 0.2|PASS case_f0_0 0.1",
        "FAIL case_f0_0 0.1;PASS case_f0_0 0.2;PASS case_f1_0 0.1|PASS case_f0_0 0.1",
    ] {
        let (success, text, runs, _) = suite_test(results, &["--retries", "1"]);
        assert!(!success && runs == 1, "{results}\n{text}");
    }
}

#[test]
fn a_pass_in_the_application_log_cannot_make_a_broken_run_retryable() {
    let results = "PASS case_f0_0 0.1;FAIL case_f0_1 0.1;NOISE|PASS case_f0_0 0.1";
    let (success, text, runs, dir) =
        suite_test(results, &["--retries", "1", "--report", "report.json"]);
    assert!(!success && runs == 1, "{text}");
    assert_eq!(report(dir.path())["passed"], 1);
    assert_eq!(report(dir.path())["success"], false);
}
