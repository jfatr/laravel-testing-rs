//! `suite test` of a file that the translator rejects whole, so its reason has no line of its own.
use std::path::Path;
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

#[test]
fn a_file_without_translation_is_named_without_a_false_line() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(&base.join("translated/Alpha.rs"), "pub fn it_loads() {}\n");
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [], "review": [{"reason": "line 12 file setup or helper"}]}}"#,
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
    );

    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .args(["suite", "test", "tests/Alpha.php"])
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("line 12 file setup or helper"), "{text}");
    assert!(!text.contains("null"), "{text}");
}
