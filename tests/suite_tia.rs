#![cfg(unix)]
//! What `suite impact` and `suite test --tia` select, through the binary, for the tests that read files.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

const CONTROLLER: &str = "<?php\nnamespace App\\Http;\nclass ContactController {\n    function index() {\n        return 1;\n    }\n}\n";
const TESTS: [(&str, &str); 4] = [
    (
        "tests/Arch/WallTest.php",
        "<?php\nuse Symfony\\Component\\Finder\\Finder;\nit('reads', fn () => (new Finder)->in(base_path('app')));\n",
    ),
    (
        "tests/Arch/DeployTest.php",
        "<?php\nuse Tests\\Support\\Manifest;\nit('deploys', fn () => Manifest::read());\n",
    ),
    (
        "tests/Feature/ContactTest.php",
        "<?php\nuse App\\Http\\ContactController;\nit('lists', fn () => (new ContactController)->index());\n",
    ),
    (
        "tests/Feature/OtherTest.php",
        "<?php\nit('adds', fn () => 1 + 1);\n",
    ),
];

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// An application with its translated tests. phpunit.xml leaves out the only case of OtherTest.
fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("app");
    write(&app.join("bootstrap/app.php"), "<?php\n");
    write(
        &app.join("composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "app/"}}, "autoload-dev": {"psr-4": {"Tests\\": "tests/"}}}"#,
    );
    write(&app.join("app/Http/ContactController.php"), CONTROLLER);
    write(
        &app.join("tests/Support/Manifest.php"),
        "<?php\nnamespace Tests\\Support;\nclass Manifest { static function read() { return file_get_contents(base_path('vapor.yml')); } }\n",
    );
    for file in ["vapor.yml", "Dockerfile", ".ai/rules/one.md"] {
        write(&app.join(file), "x\n");
    }
    let mut manifest = serde_json::Map::new();
    for (path, source) in TESTS {
        write(&app.join(path), source);
        let sha256: String = Sha256::digest(source)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        manifest.insert(
            path.into(),
            json!({"sha256": sha256, "cases": [["one", "one"]], "inactive": []}),
        );
    }
    write(
        &dir.path().join("translated/manifest.json"),
        &Value::Object(manifest).to_string(),
    );
    write(
        &dir.path().join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ncontexts = \"contexts.php\"\ndatabase = \"app_testing\"\n",
    );
    write(
        &dir.path().join("feature-excluded.json"),
        &json!({TESTS[3].0: ["one"]}).to_string(),
    );
    dir
}

/// The map of a run where WallTest read the sources, DeployTest vapor.yml and the rules, and
/// ContactTest ran the controller. `known`: how many of the tests it knows.
fn map(dir: &Path, known: usize) {
    let test = |name: &str, functions: Value, reads: Value| json!({"binary": 0, "name": name, "functions": functions, "passed": true, "millis": 0, "reads": reads});
    let tests = [
        test(TESTS[0].0, json!([]), json!([2, 3, 4])),
        test(TESTS[1].0, json!([]), json!([0, 1, 5])),
        test(TESTS[2].0, json!([0]), json!([])),
        test(TESTS[3].0, json!([]), json!([])),
    ];
    write(
        &dir.join("map.json"),
        &json!({
            "format": 1, "commit": "", "created_at": 0, "rustc": "", "cargo_args": [],
            "files": ["app/Http/ContactController.php"],
            "functions": [{"name": "App\\Http\\ContactController::index", "spans": [{"file": 0, "start": 4, "end": 6}]}],
            "binaries": [{"id": "php", "package": "php", "kind": "php", "packages": [], "opaque": false}],
            "units": [], "ignored": [],
            "reads": [".ai/rules/", ".ai/rules/one.md", "app/", "app/Http/", "app/Http/ContactController.php", "vapor.yml"],
            "boot": [".env"],
            "tests": tests[..known],
        })
        .to_string(),
    );
}

fn suite(dir: &Path, phase: &str, changed: &str, arguments: &[&str]) -> (bool, String) {
    write(&dir.join("changed"), changed);
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(dir)
        .args(["suite", phase, "--changed", "changed"])
        .args(arguments)
        .output()
        .unwrap();
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr),
    )
}

/// The test files that `suite impact` prints, or its reason to run everything.
fn impact(dir: &Path, changed: &str, arguments: &[&str]) -> Vec<String> {
    let (success, output) = suite(dir, "impact", changed, arguments);
    assert!(success, "{output}");
    output
        .lines()
        .filter_map(|line| {
            line.strip_prefix("  tests/")
                .or_else(|| line.strip_prefix("TIA: full suite — "))
        })
        .map(|line| line.split(" (0.").next().unwrap().to_string())
        .collect()
}

fn diff(path: &str, header: &str, lines: &str) -> String {
    format!("diff --git a/{path} b/{path}\n--- a/{path}\n+++ b/{path}\n{header}\n{lines}")
}

#[test]
fn a_comment_selects_the_tests_that_read_the_source() {
    let dir = project();
    map(dir.path(), 4);
    let comments = diff(
        "app/Http/ContactController.php",
        "@@ -4,0 +5,30 @@",
        &"+        // Line\n".repeat(30),
    );
    let with_map = ["--tia-map", "map.json"];
    // ContactTest names the class.
    assert_eq!(
        impact(dir.path(), &comments, &with_map),
        ["Arch/WallTest.php", "Feature/ContactTest.php"]
    );
    let code = diff(
        "app/Http/ContactController.php",
        "@@ -5 +5 @@",
        "-        return 1;\n+        return 2;\n",
    );
    assert_eq!(
        impact(dir.path(), &code, &with_map),
        ["Arch/WallTest.php", "Feature/ContactTest.php"]
    );
}

#[test]
fn a_file_outside_the_application_folders_selects_its_readers_or_everything() {
    let dir = project();
    map(dir.path(), 4);
    let with_map = ["--tia-map", "map.json"];
    assert_eq!(
        impact(dir.path(), "vapor.yml\n", &with_map),
        ["Arch/DeployTest.php"]
    );
    // New in a folder a test lists.
    assert_eq!(
        impact(dir.path(), ".ai/rules/two.md\n", &with_map),
        ["Arch/DeployTest.php"]
    );
    assert_eq!(
        impact(dir.path(), "Dockerfile\n", &with_map),
        ["no recorded test reads Dockerfile"]
    );
    assert_eq!(
        impact(dir.path(), ".env\n", &with_map),
        ["the application reads .env when it boots"]
    );
}

#[test]
fn without_a_map_the_tests_that_read_files_always_run() {
    let dir = project();
    // DeployTest reads through its helper.
    assert_eq!(
        impact(dir.path(), "app/Http/ContactController.php\n", &[]),
        [
            "Arch/DeployTest.php",
            "Arch/WallTest.php",
            "Feature/ContactTest.php"
        ]
    );
    assert_eq!(
        impact(dir.path(), "Dockerfile\n", &[]),
        ["nothing tells which tests read Dockerfile"]
    );
}

#[test]
fn a_selection_without_active_cases_is_a_green_run() {
    let dir = project();
    map(dir.path(), 3);
    // OtherTest is not in the map, since it has no case to record.
    let (success, output) = suite(dir.path(), "run", "", &["--tia", "--tia-map", "map.json"]);
    assert!(success, "{output}");
    assert!(
        output.contains("TIA: the change affects no test; nothing to run"),
        "{output}"
    );
}

#[test]
fn the_browser_tests_are_not_chosen_by_a_map_that_lacks_them() {
    let dir = project();
    map(dir.path(), 3);
    for option in ["--tia", "--tia-record"] {
        let (success, output) = suite(
            dir.path(),
            "browser",
            "",
            &["compare", option, "--tia-map", "map.json"],
        );
        assert!(!success, "{output}");
        assert!(output.contains("suite browser has no --tia"), "{output}");
        assert!(!output.contains("the change affects no test"), "{output}");
    }
}

#[test]
fn bisect_cannot_succeed_on_an_empty_tia_selection() {
    let dir = project();
    map(dir.path(), 4);
    let (success, output) = suite(
        dir.path(),
        "bisect",
        "",
        &["victim", "--tia", "--tia-map", "map.json"],
    );
    assert!(
        !success && output.contains("--tia does not go with"),
        "{output}"
    );
}
