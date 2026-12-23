//! The classes `cargo laravel-test suite contexts` writes, with the PHP of the machine.
use std::{fs, path::Path, process::Command};

// Pest and PHPUnit are not among the vendors of this repository. contexts.php asks them only
// for the test files and the `uses()` of each.
const AUTOLOAD: &str = r#"<?php
namespace Pest {
    final class TestSuite
    {
        public object $tests;
        public ?object $test = null;
        private static ?self $instance = null;
        public static function getInstance(string $root = '', string $tests = ''): self
        {
            if (self::$instance) return self::$instance;
            self::$instance = new self;
            self::$instance->tests = new class($root) {
                private array $uses;
                public function __construct(private string $root)
                {
                    $this->uses = [$root.'/tests/Feature'=>[[\Tests\TestCase::class],[],[]]];
                }
                public function get(string $file): object { return (object)['methods'=>[]]; }
            };
            return self::$instance;
        }
    }
    final class Kernel { public static function boot(mixed ...$arguments): self { return new self; } }
}
namespace PHPUnit\Framework { abstract class TestCase {} }
namespace PHPUnit\Runner {
    class Exception extends \Exception {}
    final class TestSuiteLoader { public function load(string $file): void {} }
}
namespace PHPUnit\TextUI\Configuration { final class Builder { public function build(array $arguments): void {} } }
namespace {
    require getenv('BRIDGE_AUTOLOAD');
    spl_autoload_register(static function (string $class): void {
        if ($class === 'Tests\TestCase') require __DIR__.'/../tests/TestCase.php';
    });
}
"#;

// Laravel's test case declares $app protected, and Rust reads it from outside the class. The
// trait's __get and __set open a protected property too, so ask for the visibility itself.
const CHECK: &str = r#"<?php
require $argv[1].'/vendor/autoload.php';
require $argv[2];
$contexts = require $argv[3];
$test = (new ReflectionClass($contexts['tests/Feature/HomeTest.php']))->newInstanceWithoutConstructor();
$test->app = new ArrayObject(['name'=>'app']);
echo json_encode([(new ReflectionProperty($test,'app'))->isPublic(),$test->app['name'],$contexts['tests/Unit/SumTest.php']]);
"#;

fn php(directory: &Path, arguments: &[&Path]) -> String {
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("php/vendor/autoload.php");
    let output = Command::new("php")
        .current_dir(directory)
        .args(arguments)
        .env("BRIDGE_AUTOLOAD", vendor)
        .output()
        .unwrap();
    let printed = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "{printed}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    printed
}

#[test]
fn a_generated_class_opens_the_application_of_laravels_test_case() {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner");
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for folder in ["vendor", "tests/Feature", "tests/Unit"] {
        fs::create_dir_all(root.join(folder)).unwrap();
    }
    for (file, content) in [
        ("vendor/autoload.php", AUTOLOAD),
        ("check.php", CHECK),
        ("phpunit.xml", "<phpunit/>"),
        (
            "tests/TestCase.php",
            "<?php\nnamespace Tests;\nabstract class TestCase extends \\Illuminate\\Foundation\\Testing\\TestCase {}\n",
        ),
        ("tests/Feature/HomeTest.php", "<?php\n"),
        ("tests/Unit/SumTest.php", "<?php\n"),
    ] {
        fs::write(root.join(file), content).unwrap();
    }
    let map = root.join("contexts.php");
    php(
        &root,
        &[&runner.join("contexts.php"), Path::new("Context"), &map],
    );
    let printed = php(
        &root,
        &[
            &root.join("check.php"),
            &root,
            &runner.join("lifecycle.php"),
            &map,
        ],
    );
    assert_eq!(printed, r#"[true,"app",null]"#);

    // A new test joins the map alone, and the map ends as if it had been asked for whole.
    fs::write(root.join("tests/Feature/NewTest.php"), "<?php\n").unwrap();
    fs::write(root.join("only.json"), r#"["tests/Feature/NewTest.php"]"#).unwrap();
    let full = root.join("full/contexts.php");
    fs::create_dir(root.join("full")).unwrap();
    let write = |target: &Path, only: &str| {
        let output = Command::new("php")
            .current_dir(&root)
            .arg(runner.join("contexts.php"))
            .arg("Context")
            .arg(target)
            .env(
                "BRIDGE_AUTOLOAD",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("php/vendor/autoload.php"),
            )
            .env("CONTEXTS_ONLY", only)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    // It would ask for every file if it could not read the map: this one it leaves as it was.
    fs::write(root.join("tests/Unit/OtherTest.php"), "<?php\n").unwrap();
    write(&map, "only.json");
    let partial = fs::read_to_string(&map).unwrap();
    assert!(partial.contains("NewTest.php") && !partial.contains("OtherTest.php"));
    fs::remove_file(root.join("tests/Unit/OtherTest.php")).unwrap();
    write(&full, "");
    assert_eq!(partial, fs::read_to_string(&full).unwrap());
}

#[test]
fn the_runner_avoids_the_known_crash_of_php_and_names_its_fix() {
    let crash = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/crash.php");
    let dir = tempfile::tempdir().unwrap();
    let check = dir.path().join("check.php");
    fs::write(
        &check,
        r#"<?php
require $argv[1];
use function PestRustUnit\{crashFix, crashSettings, crashWarning};
echo json_encode([
    crashFix('8.5.13'),crashFix('8.5.14'),crashFix('8.3.6'),crashFix('8.4.29'),crashFix('8.6.0'),crashFix('8.6.1'),
    count(crashSettings('8.5.10')),count(crashSettings('8.5.14')),
    str_contains(crashWarning(SIGSEGV,'8.5.10',true),'before 8.5.14'),
    str_contains(crashWarning(SIGSEGV,'8.5.10',false),'before'),
    crashWarning(SIGTERM,'8.5.10',true),
]);
"#,
    )
    .unwrap();
    let printed = php(dir.path(), &[&check, &crash]);
    assert_eq!(
        printed,
        r#"["8.5.14",null,"8.4.29",null,"8.6.1",null,1,0,true,false,null]"#
    );
}
