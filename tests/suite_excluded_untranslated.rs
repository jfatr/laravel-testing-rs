//! `suite test` of a file with a test that phpunit.xml excludes and another that has no translation.
use std::path::Path;
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// Runs `suite test` over a file with an excluded test and these tests without translation.
fn suite_test(review: &str) -> (bool, String) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(&base.join("translated/Alpha.rs"), "pub fn it_loads() {}\n");
    write(
        &base.join("translated/manifest.json"),
        &format!(
            r#"{{"tests/Alpha.php": {{"cases": [["it_loads", "it loads"]], "review": {review}}}}}"#
        ),
    );
    write(
        &base.join("translated/feature-excluded.json"),
        r#"{"tests/Alpha.php": ["it loads", "`load` → it waits"]}"#,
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
    (output.status.success(), text)
}

#[test]
fn an_excluded_test_does_not_hide_an_untranslated_one() {
    for review in [
        r#"[{"line": 9, "reason": "unsupported call"}]"#,
        r#"[{"line": 9, "reason": "unsupported call", "name": "it saves"}]"#,
    ] {
        let (success, text) = suite_test(review);
        assert!(
            !success && text.contains("tests/Alpha.php:9: unsupported call"),
            "{text}"
        );
    }
}

#[test]
fn a_test_that_php_would_not_run_is_not_an_untranslated_one() {
    let (success, text) = suite_test(
        r#"[{"line": 9, "reason": "todo", "name": "it saves", "skipped": true},
            {"line": 12, "reason": "unsupported call", "name": "`load` → it waits"}]"#,
    );
    assert!(success && text.contains("Nothing to run"), "{text}");
}
