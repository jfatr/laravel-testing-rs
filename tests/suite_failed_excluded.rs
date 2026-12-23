//! `suite test --failed` when the failed case is now in a group that phpunit.xml excludes.
use std::path::Path;
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn failed_leaves_out_a_case_that_is_now_excluded() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(
        &base.join("translated/Alpha.rs"),
        "pub fn it_works() {}\npub fn it_loads() {}\n",
    );
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [["it_works", "it works", "none"], ["it_loads", "it loads", "none"]]}}"#,
    );
    // What `suite contexts` writes for the excluded groups.
    write(
        &base.join("translated/feature-excluded.json"),
        r#"{"tests/Alpha.php": ["it loads"]}"#,
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ncontexts = \"translated/contexts.php\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
    );
    write(
        &base.join(".laravel-test/failed.json"),
        r#"{"tests/Alpha.php": ["it loads"]}"#,
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .args(["suite", "test", "--failed"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains("No failed case to run again"),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
