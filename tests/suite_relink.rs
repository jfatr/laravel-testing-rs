#![cfg(unix)]
//! `suite test` through the binary: a run that changes nothing but the durations links nothing again.
use sha2::{Digest, Sha256};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Runs both batches, with the durations of `FIRST` and `SECOND`.
const PHP: &str = r#"#!/bin/sh
[ "$1" = -l ] && exit "${LINT_STATUS:-0}"
while [ "${1##*/}" != run.php ]; do shift; done
for batch in 0 1; do
    [ $batch = 0 ] && time=$FIRST || time=$SECOND
    printf 'BATCH %s\nPASS case_f0_0 %s\n' $batch "$time"
    echo "PASS case_f0_0 $time" > "$2/$batch.results"
    touch "$2/$batch.time"
done
"#;

/// Writes to the path of `-o` a binary that lists the case of its batch.
const RUSTC: &str = r#"#!/bin/sh
if [ -n "$COMPILES" ]; then
    case " $* " in *" -o "*) echo "$*" >> "$COMPILES";; esac
fi
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
printf '#!/bin/sh\necho "case_f0_0: test"\n' > "$2"
chmod +x "$2"
case "$2" in *.rlib) touch "${2%.rlib}.forge-lto";; esac
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn check_output(dir: &Path) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            check_output(&path);
        } else {
            assert_ne!(path.file_name().unwrap(), "standalone");
            assert!(
                !matches!(
                    path.extension().and_then(|ext| ext.to_str()),
                    Some("rlib" | "forge-lto")
                ),
                "left a link input in {}",
                path.display()
            );
        }
    }
}

fn fixture() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let test = "<?php\n";
    let sha256: String = Sha256::digest(test)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    let mut rows = Vec::new();
    for name in ["Alpha", "Beta"] {
        write(&base.join(format!("app/tests/Unit/{name}.php")), test);
        write(
            &base.join(format!("translated/Unit/{name}.rs")),
            "pub fn one() -> Result<()> { Ok(()) }\n",
        );
        rows.push(format!(
            r#""tests/Unit/{name}.php": {{"sha256": "{sha256}", "cases": [["one", "one"]]}}"#
        ));
    }
    write(
        &base.join("translated/manifest.json"),
        &format!("{{{}}}", rows.join(",")),
    );
    // A file with processes of its own has a batch of its own.
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n\
         [[fresh]]\nfile = \"tests/Unit/Beta.php\"\n",
    );
    for (name, script) in [("php", PHP), ("rustc", RUSTC)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

#[test]
fn other_durations_keep_the_linked_binary() {
    let dir = fixture();
    let base = dir.path();
    let path = std::env::var("PATH").unwrap();
    let run = |first: &str, second: &str| {
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(base)
            .env("XDG_CACHE_HOME", base.join("user-cache"))
            .env("PATH", format!("{}:{path}", base.join("bin").display()))
            .env("FIRST", first)
            .env("SECOND", second)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "test"])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
        text
    };
    let text = run("0.1", "0.9");
    assert!(
        text.contains("Reused 0/2 batches and 0/1 binaries"),
        "{text}"
    );
    // Each run starts with the batch that took longest in the one before.
    for (first, second) in [("0.9", "0.1"), ("0.1", "0.9")] {
        let text = run(first, second);
        assert!(
            text.contains("Reused 2/2 batches and 1/1 binaries"),
            "{text}"
        );
    }
}

#[test]
fn one_batch_links_directly_and_a_failed_check_cannot_publish_it() {
    let dir = fixture();
    let base = dir.path();
    let path = std::env::var("PATH").unwrap();
    let log = base.join("compiles");
    let build = |lint: &str| {
        write(&log, "");
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(base)
            .env("XDG_CACHE_HOME", base.join("user-cache"))
            .env("PATH", format!("{}:{path}", base.join("bin").display()))
            .env("COMPILES", &log)
            .env("LINT_STATUS", lint)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args([
                "suite",
                "build",
                "--output",
                "out",
                "--cache",
                "cache",
                "tests/Unit/Alpha.php",
            ])
            .output()
            .unwrap();
        assert_eq!(output.status.success(), lint == "0", "{output:?}");
        check_output(&base.join("out"));
        std::fs::read_to_string(&log).unwrap()
    };
    let cold = build("0");
    assert_eq!(cold.lines().count(), 2, "{cold}");
    let batch = cold
        .lines()
        .find(|line| line.contains("/tests.rs"))
        .unwrap();
    assert!(!batch.contains("--crate-type=rlib"));
    assert!(batch.contains("-Cstrip=symbols"));
    assert!(build("0").is_empty());
    let run = std::fs::read_dir(base.join("out"))
        .unwrap()
        .flatten()
        .map(|e| e.path().join("run"))
        .find(|p| p.is_file())
        .unwrap();
    write(
        &base.join("translated/Unit/Alpha.rs"),
        "pub fn one() -> Result<()> { Err(\"failure\".into()) }\n",
    );
    assert_eq!(build("1").lines().count(), 1);
    assert!(!run.exists());
    assert_eq!(build("0").lines().count(), 1);
    assert!(run.is_file());
}

#[test]
fn unchanged_file_links_the_library_from_a_full_build() {
    let dir = fixture();
    let base = dir.path();
    let log = base.join("compiles");
    let build = |only: &[&str]| {
        write(&log, "");
        let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(base)
            .env("XDG_CACHE_HOME", base.join("user-cache"))
            .env(
                "PATH",
                format!(
                    "{}:{}",
                    base.join("bin").display(),
                    std::env::var("PATH").unwrap()
                ),
            )
            .env("COMPILES", &log)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "build", "--output", "out", "--cache", "cache"])
            .args(only)
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        check_output(&base.join("out"));
        std::fs::read_to_string(&log).unwrap()
    };
    let full = build(&[]);
    assert_eq!(full.matches("/tests.rs").count(), 2, "{full}");
    let file = &["tests/Unit/Alpha.php"];
    let link = build(file);
    assert_eq!(link.lines().count(), 1, "{link}");
    assert!(link.contains("/main.rs"), "{link}");
    assert!(build(file).is_empty());
    write(
        &base.join("translated/Unit/Alpha.rs"),
        "pub fn one() -> Result<()> { Err(\"changed\".into()) }\n",
    );
    let changed = build(file);
    assert_eq!(changed.lines().count(), 1, "{changed}");
    assert!(
        changed.contains("/tests.rs") && !changed.contains("--crate-type=rlib"),
        "{changed}"
    );
}

#[test]
fn the_runtime_is_shared_across_concurrent_projects_and_checked_on_reuse() {
    let compiler = fixture();
    let first = fixture();
    let second = fixture();
    let cache = compiler.path().join("user-cache");
    let path = format!(
        "{}:{}",
        compiler.path().join("bin").display(),
        std::env::var("PATH").unwrap()
    );
    let build = |project: &Path| {
        let log = project.join("compiles");
        write(&log, "");
        Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
            .current_dir(project)
            .env("PATH", &path)
            .env("XDG_CACHE_HOME", &cache)
            .env("COMPILES", log)
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .args(["suite", "build", "--output", "out", "--cache", "cache"])
            .spawn()
            .unwrap()
    };
    let compiles = |project: &Path| {
        std::fs::read_to_string(project.join("compiles"))
            .unwrap()
            .matches("/unit_runtime.rs")
            .count()
    };
    let mut left = build(first.path());
    let mut right = build(second.path());
    assert!(left.wait().unwrap().success());
    assert!(right.wait().unwrap().success());
    assert_eq!(compiles(first.path()) + compiles(second.path()), 1);

    let entry = std::fs::read_dir(cache.join("laravel-testing-rs/suite-runtime"))
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .find(|entry| entry.is_dir())
        .unwrap();
    write(&entry.join("run"), "corrupted runtime");
    assert!(build(second.path()).wait().unwrap().success());
    assert_eq!(compiles(second.path()), 1);
    assert!(build(first.path()).wait().unwrap().success());
    assert_eq!(compiles(first.path()), 0);
}
