//! `suite test` of a file whose only test has a dataset and is in a group that phpunit.xml excludes.
use std::path::Path;
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn an_excluded_test_with_a_dataset_leaves_nothing_to_run() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(&base.join("translated/Alpha.rs"), "pub fn it_loads() {}\n");
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [["it_loads", "it loads with data set \"(1)\""]]}}"#,
    );
    write(
        &base.join("translated/feature-excluded.json"),
        r#"{"tests/Alpha.php": ["it loads"]}"#,
    );
    write(
        &base.join("translated/contexts.php"),
        "<?php\nnamespace {\nreturn array (\n  'tests/Alpha.php' => NULL,\n);\n}\n",
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ncontexts = \"translated/contexts.php\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .args(["suite", "test", "tests/Alpha.php"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(
        output.status.success() && text.contains("Nothing to run"),
        "{text}"
    );
}
