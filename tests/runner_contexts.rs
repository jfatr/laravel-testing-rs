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
                    $this->uses = [$root.'/tests/Feature'=>[[\Tests\TestCase::class],[],[]],$root.'/tests/Feature/OtherTest.php'=>[[\Tests\OtherCase::class],[],[]]];
                }
                public function get(string $file): object { return (object)['methods'=>[]]; }
            };
            return self::$instance;
        }
    }
    final class Kernel { public static function boot(mixed ...$arguments): self { return new self; } }
}
namespace Pest\Bootstrappers { final class BootFiles { public function boot(): void {} } }
namespace PHPUnit\Framework {
    abstract class TestCase {
        protected function assertPreConditions(): void {}
        protected function assertPostConditions(): void {}
    }
}
namespace PHPUnit\Event { final class Facade { public static function emitter(): object { return new \stdClass; } } }
namespace PHPUnit\Metadata\Api {
    // The ordered lists PHPUnit supplies include the default methods.
    final class HookMethods {
        public function hookMethods(string $class): array {
            $extra = $class==='WithAttributes';
            return array_map(static fn($methods)=>new class($methods) {
                public function __construct(private array $methods) {}
                public function methodNamesSortedByPriority(): array { return $this->methods; }
            },[
                'before'=>$extra ? ['first','setUp'] : ['setUp'],
                'preCondition'=>['assertPreConditions'],
                'postCondition'=>$extra ? ['assertPostConditions','invariant'] : ['assertPostConditions'],
                'after'=>$extra ? ['tearDown','last'] : ['tearDown'],
            ]);
        }
    }
}
namespace PHPUnit\Runner {
    class Exception extends \Exception {}
    final class TestSuiteLoader { public function load(string $file): void {} }
}
namespace PHPUnit\TextUI\Configuration { final class Builder { public function build(array $arguments): void {} } }
namespace {
    require getenv('BRIDGE_AUTOLOAD');
    spl_autoload_register(static function (string $class): void {
        if (in_array($class,['Tests\TestCase','Tests\OtherCase'],true)) require __DIR__.'/../tests/'.substr($class,6).'.php';
    });
}
"#;

// Laravel's test case declares $app protected, and Rust reads it from outside the class. The
// trait's __get and __set open a protected property too, so ask for the visibility itself.
// A pool declares the classes of its tests, whose paths are absolute, before it forks.
const CHECK: &str = r#"<?php
use PestRustUnit\Suite;
require __DIR__.'/vendor/autoload.php';
require $argv[1];
(new ReflectionProperty(Suite::class,'config'))->setValue(null,['root'=>__DIR__,'contexts'=>$argv[2]]);
(new ReflectionProperty(Suite::class,'hooks'))->setValue(null,[]);
Suite::initialize(new Illuminate\Foundation\Application(__DIR__),[__DIR__.'/tests/Feature/HomeTest.php',__DIR__.'/tests/Unit/SumTest.php']);
$home = Suite::contextFor('tests/Feature/HomeTest.php');
$declared = [class_exists($home,false),class_exists(Suite::contextFor('tests/Feature/OtherTest.php'),false)];
$test = (new ReflectionClass($home))->newInstanceWithoutConstructor();
$test->app = new ArrayObject(['name'=>'app']);
$open = array_map(static fn($name)=>(new ReflectionProperty($test,$name))->isPublic(),['app','user']);
echo json_encode([...$declared,...$open,$test->app['name'],Suite::contextFor('tests/Unit/SumTest.php')]);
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
fn a_pool_declares_the_classes_of_its_tests_and_opens_their_properties() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for (file, content) in [
        ("vendor/autoload.php", AUTOLOAD),
        ("bootstrap/app.php", "<?php\n"),
        ("check.php", CHECK),
        ("phpunit.xml", "<phpunit/>"),
        (
            "laravel-testing.toml",
            "root = \".\"\ntests = \"rust\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
        ),
        ("rust/enums.rs", ""),
        (
            "tests/TestCase.php",
            "<?php\nnamespace Tests;\nabstract class TestCase extends \\Illuminate\\Foundation\\Testing\\TestCase { protected ?\\ArrayObject $user; }\n",
        ),
        ("tests/Feature/HomeTest.php", "<?php\n"),
        ("tests/Feature/OtherTest.php", "<?php\n"),
        ("tests/Unit/SumTest.php", "<?php\n"),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }
    // Two test cases, so that the class of the other test is not the one of the pool's.
    fs::write(
        root.join("tests/OtherCase.php"),
        "<?php\nnamespace Tests;\nabstract class OtherCase extends TestCase {}\n",
    )
    .unwrap();
    let vendor = Path::new(env!("CARGO_MANIFEST_DIR")).join("php/vendor/autoload.php");
    let existing = root.join("rust/contexts.php");
    fs::write(&existing, "<?php return ['user'];").unwrap();
    let refused = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(&root)
        .args(["suite", "contexts"])
        .env("BRIDGE_AUTOLOAD", &vendor)
        .output()
        .unwrap();
    assert!(!refused.status.success());
    assert!(String::from_utf8_lossy(&refused.stderr).contains("Refusing to replace"));
    assert_eq!(
        fs::read_to_string(&existing).unwrap(),
        "<?php return ['user'];"
    );
    fs::remove_file(existing).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(&root)
        .args(["suite", "contexts"])
        .env("BRIDGE_AUTOLOAD", vendor)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let suite = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/suite.php");
    let map = root.join("rust/contexts.php");
    // With the map in OPcache, as in a run.
    for opcache in ["0", "1"] {
        let setting = format!("-dopcache.enable_cli={opcache}");
        let check = root.join("check.php");
        let printed = php(&root, &[Path::new(&setting), &check, &suite, &map]);
        assert_eq!(printed, r#"[true,false,true,true,"app",null]"#);
    }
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

#[test]
fn failed_conditions_still_tear_down_and_release_the_pest_test() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("vendor")).unwrap();
    fs::write(root.join("vendor/autoload.php"), AUTOLOAD).unwrap();
    fs::write(
        root.join("check.php"),
        r#"<?php
use PestRustUnit\Suite;
require __DIR__.'/vendor/autoload.php';
require $argv[1].'/suite.php';
require $argv[1].'/lifecycle.php';
(new ReflectionProperty(Suite::class,'config'))->setValue(null,['root'=>__DIR__,'database'=>'app_testing','template'=>null]);
(new ReflectionProperty(Suite::class,'hooks'))->setValue(null,[]);
$suite = Pest\TestSuite::getInstance(__DIR__);
class Probe {
    use PestRustUnit\FeatureLifecycle;
    public function __construct(private string $failure) {}
    protected function setUp(): void { echo 'setup '; }
    protected function tearDown(): void { echo 'down '; }
    protected function assertPreConditions(): void {
        echo 'pre ';
        if ($this->failure==='pre') throw new Exception('early');
    }
    protected function assertPostConditions(): void {
        echo 'post ';
        if ($this->failure==='post') throw new Exception('late');
    }
}
class WithAttributes extends Probe {
    private function first(): void { echo 'first '; }
    protected function invariant(): void { throw new Exception('invariant'); }
    protected function last(): void { echo 'last '; }
}
foreach (['pre','post','none','attributes'] as $phase) {
    $test = $phase==='attributes' ? new WithAttributes($phase) : new Probe($phase);
    try {
        $test->laravelTestingRsOpen('tests/Feature/HomeTest.php');
        $test->laravelTestingRsBeforeBody();
        echo 'body ';
        $test->laravelTestingRsClose(passed:true);
    } catch (Exception $error) {
        $test->laravelTestingRsClose();
        echo $error->getMessage().' ';
    }
    if ($suite->test!==null) throw new Exception('retained test');
}
"#,
    )
    .unwrap();
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner");
    assert_eq!(
        php(root, &[Path::new("check.php"), &runner]),
        concat!(
            "setup pre down early setup pre body post down late setup pre body post down ",
            "first setup pre body post down last invariant "
        )
    );
}
