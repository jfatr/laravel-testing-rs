#![cfg(unix)]
//! The slowest tests of a run, with a PHP that prints the results of `RESULTS`.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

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

#[test]
fn a_slow_test_that_fails_is_among_the_slowest() {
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
            r#"{{"tests/Alpha.php": {{"sha256": "{sha256}", "cases": [["one", "one"], ["two", "two"]]}}}}"#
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

    let path = std::env::var("PATH").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env(
            "RESULTS",
            "PASS case_f0_0 2.0\nFAIL case_f0_1 10.0\ncase_f0_1: it is late",
        )
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .args(["suite", "test", "--report", "report.json"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let report = std::fs::read(base.join("report.json")).expect(&text);
    let report: serde_json::Value = serde_json::from_slice(&report).unwrap();
    assert_eq!(
        report["slowest"][0]["test"], "tests/Alpha.php: two",
        "{text}"
    );
}
