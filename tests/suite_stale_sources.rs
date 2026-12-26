#![cfg(unix)]
//! `suite test` translates a test again when a source or a helper whose values it copied changes. The
//! translator runs in the real PHP; the rest of the run is not needed and stops.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn constant(name: &str, max: u32) -> String {
    format!("<?php\nnamespace App\\Support;\nfinal class {name} {{ public const MAX = {max}; }}\n")
}

fn test_of(name: &str) -> String {
    format!(
        "<?php\nuse App\\Support\\{name};\ntest('limit', function (int $max) {{ expect($max)->toBeGreaterThan(1); }})->with([[{name}::MAX]]);\n"
    )
}

fn enumeration(name: &str) -> String {
    format!("<?php\nnamespace App\\Enums;\nenum {name}: string {{ case One = 'one'; }}\n")
}

/// Its rows are the files of app/Enums.
const LISTING: &str = r#"<?php
use Illuminate\Support\Str;
$dir = realpath(__DIR__.'/../../app/Enums');
$files = $dir === false ? [] : collect(new RecursiveIteratorIterator(new RecursiveDirectoryIterator($dir)))
    ->filter(fn (SplFileInfo $f) => $f->isFile() && $f->getExtension() === 'php')
    ->map(fn (SplFileInfo $f) => $f->getPathname())->values()->all();
$rows = [];
foreach ($files as $file) {
    $text = file_get_contents($file);
    if (! preg_match('/^namespace\s+(.+);/m', $text, $ns)) { continue; }
    if (! preg_match('/^enum\s+(\w+)/m', $text, $enum)) { continue; }
    $class = trim($ns[1]).'\\'.$enum[1];
    $short = Str::after($class, 'App\\Enums\\');
    $rows[] = [$short, $class, $file];
}
test('listed', function (string $short, string $class, string $file) { expect($short)->toBeString(); })->with($rows);
"#;

/// Its file of helpers: a function that calls one of another file, and a dataset.
const PEST: &str = r#"<?php
use App\Support\Other;
uses(Tests\TestCase::class)->in('Feature');
function ceiling(): int { return base_amount() + 1; }
dataset('valid amounts', [[501]]);
expect()->extend('toBeSmall', function () { $this->toBeLessThan(301); });
"#;

fn amount(name: &str, value: u32) -> String {
    format!("<?php\nfunction {name}(): int {{ return {value}; }}\n")
}

fn helped(body: &str) -> String {
    format!("<?php\ntest('helped', {body};\n")
}

fn suite(base: &Path, phase: &str) -> String {
    let path = std::env::var("PATH").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env("REAL_PATH", &path)
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .args(["suite", phase])
        .output()
        .unwrap();
    String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr)
}

fn project(base: &Path, translate: &str) {
    let app = base.join("app");
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("tenancy/vendor/autoload.php");
    write(
        &app.join("vendor/autoload.php"),
        &format!("<?php return require '{}';", vendor.display()),
    );
    write(&app.join("bootstrap/app.php"), "<?php\n");
    write(
        &base.join("laravel-testing.toml"),
        &format!(
            "root = \"app\"\ntests = \"rust\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n\
             [translate]\n{translate}\n"
        ),
    );
    std::fs::create_dir(base.join("rust")).unwrap();
    for (name, script) in [
        (
            "php",
            "#!/bin/sh\ncase \"$*\" in *source.php*) PATH=$REAL_PATH exec php \"$@\" ;; esac\nexit 1\n",
        ),
        ("rustfmt", "#!/bin/sh\n"),
    ] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn translated(base: &Path, name: &str) -> String {
    std::fs::read_to_string(base.join(format!("rust/Unit/{name}.rs"))).unwrap()
}

#[test]
fn a_changed_source_translates_only_the_tests_that_use_it() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let app = base.join("app");
    project(base, "sources = [\"app/Support\", \"app/Enums\"]");
    for (name, max) in [("Limits", 41), ("Other", 7)] {
        write(
            &app.join(format!("app/Support/{name}.php")),
            &constant(name, max),
        );
        write(
            &app.join(format!("tests/Unit/{name}Test.php")),
            &test_of(name),
        );
    }
    write(&app.join("app/Enums/First.php"), &enumeration("First"));
    write(&app.join("tests/Unit/ListingTest.php"), LISTING);

    let text = suite(base, "translate");
    assert!(text.contains("Translated 3 files"), "{text}");
    assert!(translated(base, "LimitsTest").contains("Int(41)"));
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");

    write(&app.join("app/Support/Limits.php"), &constant("Limits", 42));
    let text = suite(base, "test");
    assert!(text.contains("Translated 1 files"), "{text}");
    assert!(translated(base, "LimitsTest").contains("Int(42)"));

    // A source that no test uses.
    write(&app.join("app/Support/Unused.php"), &constant("Unused", 1));
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");

    // A new file in a folder that a dataset lists.
    write(&app.join("app/Enums/Second.php"), &enumeration("Second"));
    let text = suite(base, "test");
    assert!(text.contains("Translated 1 files"), "{text}");
    assert!(translated(base, "ListingTest").contains("Second"));
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");
}

#[test]
fn a_changed_helper_translates_only_the_tests_that_use_it() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let app = base.join("app");
    project(
        base,
        "helpers = [\"tests/Pest.php\", \"tests/Helpers/*.php\"]",
    );
    write(&app.join("tests/Pest.php"), PEST);
    for (name, value) in [("base_amount", 77), ("other_amount", 7)] {
        write(
            &app.join(format!("tests/Helpers/{name}.php")),
            &amount(name, value),
        );
    }
    for (name, body) in [
        // Only through a function of tests/Pest.php.
        (
            "Nested",
            "function () { expect(ceiling())->toBeGreaterThan(5); })",
        ),
        (
            "Dataset",
            "function (int $n) { expect($n)->toBeInt(); })->with('valid amounts')",
        ),
        ("Extension", "function () { expect(3)->toBeSmall(); })"),
        // The name of a helper in a comment or a variable is not a use of it.
        (
            "Alone",
            "function () { $ceiling = 1; /* other_amount() */ expect($ceiling)->toBeInt(); })",
        ),
    ] {
        write(
            &app.join(format!("tests/Unit/{name}Test.php")),
            &helped(body),
        );
    }

    let text = suite(base, "translate");
    assert!(text.contains("Translated 4 files"), "{text}");
    assert!(translated(base, "NestedTest").contains("77"));
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");

    write(
        &app.join("tests/Helpers/base_amount.php"),
        &amount("base_amount", 78),
    );
    let text = suite(base, "test");
    assert!(text.contains("Translated 1 files"), "{text}");
    assert!(translated(base, "NestedTest").contains("78"));

    // A helper that no test uses.
    write(
        &app.join("tests/Helpers/other_amount.php"),
        &amount("other_amount", 8),
    );
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");

    write(
        &app.join("tests/Pest.php"),
        &PEST.replace("501", "502").replace("301", "302"),
    );
    let text = suite(base, "test");
    assert!(text.contains("Translated 3 files"), "{text}");
    assert!(translated(base, "DatasetTest").contains("502"));
    assert!(translated(base, "ExtensionTest").contains("302"));

    // A test that could not be translated can need any helper, such as one that was missing.
    write(
        &app.join("tests/Unit/MissingTest.php"),
        &helped("function () { expect(late_amount())->toBeGreaterThan(5); })"),
    );
    let text = suite(base, "test");
    assert!(
        text.contains("incomplete: tests/Unit/MissingTest.php"),
        "{text}"
    );
    write(
        &app.join("tests/Helpers/other_amount.php"),
        &(amount("other_amount", 8) + "function late_amount(): int { return 9; }\n"),
    );
    let text = suite(base, "test");
    assert!(text.contains("Translated 1 files"), "{text}");
    let text = suite(base, "test");
    assert!(!text.contains("Translated"), "{text}");
}

/// A loop within another runs whole in PHP, unless it checks something: then Rust says at which step.
#[test]
fn a_nested_loop_runs_whole_in_php() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base, "");
    let test = |name: &str, body: &str| {
        write(
            &base.join(format!("app/tests/Unit/{name}Test.php")),
            &format!(
                "<?php\ntest('nested', function () {{\n    $seen = [];\n    for ($x = 0; $x < 3; $x++) {{\n        \
                 for ($y = 0; $y < 3; $y++) {{\n            {body}\n        }}\n    }}\n    expect($seen)->toHaveCount(3);\n}});\n"
            ),
        );
    };
    test("Plain", "$seen[md5((string) $x)] = strrev((string) $y);");
    test(
        "Checked",
        "$seen[md5((string) $x)] = strrev((string) $y); expect($seen)->not->toBeEmpty();",
    );

    let text = suite(base, "translate");
    assert!(text.contains("Translated 2 files"), "{text}");
    let plain = translated(base, "PlainTest");
    assert!(!plain.contains("0i64..3i64"), "{plain}");
    let checked = translated(base, "CheckedTest");
    assert_eq!(checked.matches("0i64..3i64").count(), 2, "{checked}");
}
