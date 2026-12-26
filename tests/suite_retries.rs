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
touch "$2/0.time"
case "$results" in *FAIL*) exit 1 ;; esac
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
    let path = std::env::var("PATH").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(dir.path())
        .env(
            "PATH",
            format!("{}:{path}", dir.path().join("bin").display()),
        )
        .env("HOME", dir.path())
        .env("RESULTS", results)
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .env_remove("GITHUB_STEP_SUMMARY")
        .args(["suite", "test"])
        .args(arguments)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let runs = std::fs::read_to_string(dir.path().join("runs")).unwrap_or_default();
    (output.status.success(), text, runs.lines().count(), dir)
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
