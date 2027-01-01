#![cfg(unix)]
//! `suite test --failed` after a run that stopped before any case ran.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

/// The runner fails, as when the application cannot boot; `php -l` accepts any file.
const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit 0
echo "Cannot boot the application" >&2
echo "MallocLargeCache=$MallocLargeCache. PGGSSENCMODE=$PGGSSENCMODE." >&2
exit 1
"#;

/// Writes to the path of `-o` a binary that lists the one case of the batch.
const RUSTC: &str = r#"#!/bin/sh
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
printf '#!/bin/sh\necho "case_f0_0: test"\n' > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite of one file, tests/Alpha.php, with one case.
fn project(base: &Path) {
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), test);
    write(
        &base.join("translated/Alpha.rs"),
        "pub fn it_works() -> Result<()> { Ok(()) }\n",
    );
    write(
        &base.join("translated/manifest.json"),
        &format!(
            r#"{{"tests/Alpha.php": {{"sha256": "{sha256}", "cases": [["it_works", "it works", "none"]]}}}}"#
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
}

fn suite_test(base: &Path, arguments: &[&str]) -> Output {
    let path = std::env::var("PATH").unwrap();
    Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .args(["suite", "test"])
        .args(arguments)
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr)
}

#[test]
fn failed_does_not_succeed_after_a_run_that_ran_no_case() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path());

    let first = suite_test(dir.path(), &[]);
    assert!(
        !first.status.success() && text(&first).contains("0 failed of 1 cases"),
        "{}",
        text(&first)
    );

    let again = suite_test(dir.path(), &["--failed"]);
    assert!(
        !again.status.success(),
        "--failed succeeded and no case ever ran: {}",
        text(&again)
    );
}

#[test]
#[cfg(target_os = "macos")]
fn the_runner_gives_php_the_settings_that_macos_needs_unless_they_are_set() {
    let dir = tempfile::tempdir().unwrap();
    project(dir.path());
    let run = |set: Option<&str>| {
        let path = std::env::var("PATH").unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
        command
            .current_dir(dir.path())
            .env(
                "PATH",
                format!("{}:{path}", dir.path().join("bin").display()),
            )
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "test"]);
        for name in ["MallocLargeCache", "PGGSSENCMODE"] {
            match set {
                Some(value) => command.env(name, value),
                None => command.env_remove(name),
            };
        }
        text(&command.output().unwrap())
    };
    for (set, line) in [
        (None, "MallocLargeCache=0. PGGSSENCMODE=disable."),
        (Some("1"), "MallocLargeCache=1. PGGSSENCMODE=1."),
    ] {
        let output = run(set);
        assert!(output.contains(line), "{line}\n\n{output}");
    }
}
