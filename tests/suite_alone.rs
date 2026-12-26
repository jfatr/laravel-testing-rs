#![cfg(unix)]
//! The binary of a single test file: one rustc, its PHP checked meanwhile, and what rustc keeps of it.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// `php -l` fails with INVALID. The rest passes the cases that the binary lists, once it is there.
const PHP: &str = r#"#!/bin/sh
if [ "$1" = -l ]; then
    [ -z "$INVALID" ] || { echo "syntax error"; exit 255; }
    exit 0
fi
while [ "${1##*/}" != run.php ]; do shift; done
i=0
until ls "$2"/*.ready > /dev/null 2>&1; do
    [ ! -f "$2/build.failed" ] && [ $i -lt 2000 ] || exit 1
    i=$((i+1)); sleep 0.01
done
mkdir "$2/0"
echo "BATCH 0"
"$BASE"/.laravel-test/out/*/run --list | sed 's/: test/ 0.1/; s/^/PASS /'
touch "$2/0.time"
"#;

/// Logs what it compiles. With DAMAGED, it fails with what it kept, as after a crash.
const RUSTC: &str = r#"#!/bin/sh
all="$*"
for argument; do case "$argument" in *.rs) source=$argument ;; -Cincremental=*) kept=${argument#*=} ;; esac; done
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
echo "${source##*/}${kept:+ incremental}" >> "$BASE/compiled"
if [ -n "$kept" ]; then
    [ -z "$DAMAGED" ] || { echo "damaged"; exit 101; }
    mkdir -p "$kept/krate"
fi
cases=$(grep -hoE '"case_f[0-9]+_[0-9]+"' "$source" | tr -d '"' | sort -u)
{ echo '#!/bin/sh'; for case in $cases; do echo "echo '$case: test'"; done; } > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite of tests/Alpha.php, whose case has `body`.
fn project(body: &str) -> tempfile::TempDir {
    use sha2::{Digest, Sha256};
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let sha256: String = Sha256::digest("<?php\n")
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(
        &base.join("translated/Alpha.rs"),
        &format!("pub fn one() -> Result<()> {{ {body} }}\n"),
    );
    write(
        &base.join("translated/manifest.json"),
        &format!(r#"{{"tests/Alpha.php": {{"sha256": "{sha256}", "cases": [["one", "one"]]}}}}"#),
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

/// `suite test`, and what rustc compiled.
fn suite_test(base: &Path, environment: &[(&str, &str)]) -> (bool, String, Vec<String>) {
    let path = std::env::var("PATH").unwrap();
    let log = base.join("compiled");
    let _ = std::fs::remove_file(&log);
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env("BASE", base)
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .envs(environment.iter().copied())
        .args(["suite", "test"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    let compiled = std::fs::read_to_string(&log).unwrap_or_default();
    let compiled = compiled.lines().map(str::to_string).collect();
    (output.status.success(), text, compiled)
}

#[test]
fn a_test_file_alone_takes_one_rustc() {
    let dir = project("Ok(())");
    let (success, text, compiled) = suite_test(dir.path(), &[]);
    assert!(success && text.contains("1 passed"), "{text}");
    assert_eq!(compiled, ["unit_runtime.rs", "tests.rs"], "{text}");
    let (success, text, compiled) = suite_test(dir.path(), &[]);
    assert!(
        success && text.contains("Reused 1/1 batches and 1/1 binaries") && compiled.is_empty(),
        "{text}"
    );
}

#[test]
fn a_binary_whose_php_is_not_valid_is_not_kept() {
    let dir = project("Ok(())");
    for _ in 0..2 {
        let (success, text, _) = suite_test(dir.path(), &[("INVALID", "1")]);
        assert!(!success && text.contains("Invalid PHP in"), "{text}");
        assert!(!text.contains("PASS"), "{text}");
    }
    let (success, text, compiled) = suite_test(dir.path(), &[]);
    assert!(success && text.contains("1 passed"), "{text}");
    assert_eq!(compiled, ["tests.rs"], "{text}");
}

#[test]
fn a_long_file_compiles_incrementally_and_whole_when_that_fails() {
    let dir = project(&format!("/* {} */ Ok(())", "long ".repeat(3_000)));
    let kept = dir.path().join(".laravel-test/out/incremental");
    let (success, text, compiled) = suite_test(dir.path(), &[]);
    assert!(success, "{text}");
    assert_eq!(compiled, ["unit_runtime.rs", "tests.rs incremental"]);
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 1);

    write(
        &dir.path().join("translated/Alpha.rs"),
        &format!(
            "pub fn one() -> Result<()> {{ /* {} */ Ok(()) }}\n",
            "other ".repeat(3_000)
        ),
    );
    let (success, text, compiled) = suite_test(dir.path(), &[("DAMAGED", "1")]);
    assert!(success && text.contains("1 passed"), "{text}");
    assert_eq!(compiled, ["tests.rs incremental", "tests.rs"], "{text}");
    assert_eq!(std::fs::read_dir(&kept).unwrap().count(), 0);
}
