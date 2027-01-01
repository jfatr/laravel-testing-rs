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
    seeded(base, phase, None)
}

fn seeded(base: &Path, phase: &str, seeds: Option<&str>) -> String {
    let path = std::env::var("PATH").unwrap();
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
    command.env_remove("SPEC_SEEDS");
    if let Some(seeds) = seeds {
        command.env("SPEC_SEEDS", seeds);
    }
    let output = command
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

/// The rows come from the nearest file that has the name, and from a variable of the process.
#[test]
fn what_was_not_there_translates_the_tests_that_asked_for_it() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let app = base.join("app");
    project(base, "sources = []");
    let rows = |n: u32| format!("<?php\ndataset('amounts', [[{n}]]);\n");
    write(&app.join("tests/Datasets.php"), &rows(51));
    write(
        &app.join("tests/Unit/AmountTest.php"),
        "<?php\ntest('amount', function (int $n) { expect($n)->toBeGreaterThan(1); })->with('amounts');\n",
    );
    write(
        &app.join("tests/Unit/SeedTest.php"),
        "<?php\ntest('seed', function (int $n) { expect($n)->toBeGreaterThan(0); })->with(range(1, max(1, (int) env('SPEC_SEEDS', 2))));\n",
    );

    let text = suite(base, "translate");
    assert!(text.contains("Translated 2 files"), "{text}");
    assert!(translated(base, "AmountTest").contains("Int(51)"));
    let again = |seeds: Option<&str>, count: u32| {
        let text = seeded(base, "test", seeds);
        if count == 0 {
            assert!(!text.contains("Translated"), "{text}");
        } else {
            assert!(
                text.contains(&format!("Translated {count} files")),
                "{text}"
            );
        }
    };
    again(None, 0);

    let two = translated(base, "SeedTest");
    again(Some("3"), 1);
    assert_ne!(translated(base, "SeedTest"), two);
    again(Some("3"), 0);
    again(None, 1);
    assert_eq!(translated(base, "SeedTest"), two);

    write(&app.join("tests/Unit/Datasets.php"), &rows(52));
    again(None, 1);
    assert!(translated(base, "AmountTest").contains("Int(52)"));
    std::fs::remove_file(app.join("tests/Unit/Datasets.php")).unwrap();
    write(&app.join("tests/Unit/Datasets/more.php"), &rows(53));
    again(None, 1);
    assert!(translated(base, "AmountTest").contains("Int(53)"));
    again(None, 0);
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

/// A loop within another runs whole in PHP, unless it checks something, which Rust does step by step, or
/// PHP's copies of the locals would not be enough.
#[test]
fn a_nested_loop_runs_whole_in_php() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base, "");
    let nested = |body: &str| {
        format!(
            "foreach ([1, 2] as $a) {{ foreach ([3, 4] as $b) {{ $seen[] = strrev(md5((string) ($a + $b))); {body} }} }}"
        )
    };
    let plain = nested("");
    let cases = [
        ("Plain", plain.clone()),
        ("Checked", nested("expect($seen)->not->toBeEmpty();")),
        (
            "Caught",
            format!(
                "try {{ {} }} catch (Throwable $e) {{ expect($e->getMessage())->toBe('a'); }}",
                nested("intdiv(1, $b - 4);")
            ),
        ),
        (
            "Shared",
            format!("$add = function () use (&$seen) {{ $seen[] = 1; }}; $add(); {plain}"),
        ),
        (
            "Files",
            nested("file_put_contents(sys_get_temp_dir().'/row-'.$a.$b, 'red');"),
        ),
        ("Compact", nested("$seen[] = compact('seen');")),
        (
            "Outer",
            format!(
                "foreach ([5, 6] as $c) {{ expect($c)->toBeGreaterThan(0); foreach ([1, 2] as $d) {{ {plain} if ($d === 2) continue 2; }} $seen[] = $c; }}"
            ),
        ),
        (
            "Jump",
            format!(
                "foreach ([5, 6] as $c) {{ expect($c)->toBeGreaterThan(0); {} }}",
                nested("if ($b === 4) break 3;")
            ),
        ),
    ];
    for (name, body) in &cases {
        write(
            &base.join(format!("app/tests/Unit/{name}Test.php")),
            &format!(
                "<?php\ntest('nested', function () {{\n$seen = [];\n{body}\nexpect($seen)->toBeArray();\n}});\n"
            ),
        );
    }

    let text = suite(base, "translate");
    assert!(text.contains("Translated 8 files"), "{text}");
    for (name, _) in &cases {
        let path = base.join(format!("rust/Unit/{name}Test.rs"));
        let code = std::fs::read_to_string(path).unwrap_or_default();
        let whole = code.contains("return [$a ?? null");
        assert!(!code.contains("$@"), "{name}: {code}");
        // In the outer loop with checks, the loops inside it.
        assert_eq!(whole, ["Plain", "Outer"].contains(name), "{name}: {code}");
    }
    // The case that writes files keeps the process of its own that its steps ask for.
    let manifest = std::fs::read_to_string(base.join("rust/manifest.json")).unwrap();
    assert_eq!(manifest.matches("isolated").count(), 1, "{manifest}");
}

#[test]
fn an_edit_during_translation_cannot_certify_old_code() {
    // Change the real file after the compiler has read its source.
    let script = r#"
        require $argv[1];
        mkdir('tests');
        file_put_contents('tests/ATest.php', "<?php test('first', function () { expect(true)->toBeTrue(); });");
        $compiler = new UnitCompiler([]);
        $parser = new class($parser) {
            function __construct(private $parser) {}
            function parse($source) {
                file_put_contents('tests/ATest.php',str_replace('first','second',$source));
                return $this->parser->parse($source);
            }
        };
        $enums = [];
        try {
            translate($compiler,'tests/ATest.php',getcwd(),getcwd(),$enums);
        } catch (RuntimeException $error) {
            if ($error->getMessage()==='Changed while translating tests/ATest.php') exit(0);
            throw $error;
        }
        exit(1);
    "#;
    let temp = tempfile::tempdir().unwrap();
    let result = Command::new("php")
        .current_dir(temp.path())
        .args(["-r", script])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/source.php"))
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(!temp.path().join("ATest.rs").exists());
}
