#![cfg(unix)]
//! A pool loads the classes of the framework that its slots loaded, and none of the application.
use std::{fs, path::Path, process::Command};

fn php(code: &str, arguments: &[&Path]) -> String {
    php_with("disable_functions=", code, arguments)
}

fn php_with(setting: &str, code: &str, arguments: &[&Path]) -> String {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner");
    let output = Command::new("php")
        .args(["-d", "auto_prepend_file=", "-d", setting, "-r", code])
        .arg(runner)
        .args(arguments)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// Composer's loader, for the few classes of the test.
const LOADER: &str = r#"
namespace Composer\Autoload {
    final class ClassLoader
    {
        private static array $loaders = [];
        public function __construct(private string $root)
        {
            self::$loaders[] = $this;
            spl_autoload_register(function (string $name): void { if ($file = $this->findFile($name)) require $file; });
        }
        public static function getRegisteredLoaders(): array { return self::$loaders; }
        public function findFile(string $name): string|false
        {
            $file = "$this->root/".['Frame\A'=>'vendor/laravel/framework/A.php','Frame\B'=>'vendor/laravel/framework/B.php','Frame\F'=>'vendor/laravel/framework/F.php',
                'Dep\C'=>'vendor/dep/c/C.php','Other\D'=>'vendor/other/d/D.php','App\E'=>'app/E.php'][$name] ?? '';
            return is_file($file) ? $file : false;
        }
    }
}
namespace {
    new Composer\Autoload\ClassLoader($argv[2]);
    require "$argv[1]/classes-kept.php";
    use PestRustUnit\KeptClasses;
"#;

#[test]
fn a_pool_loads_what_its_slots_loaded_of_the_framework() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    let queue = dir.path().join("queue");
    let kept = dir.path().join("classes.json");
    fs::create_dir(&queue).unwrap();
    for (file, code) in [
        (
            "vendor/laravel/framework/A.php",
            "namespace Frame; interface A {}",
        ),
        (
            "vendor/laravel/framework/B.php",
            "namespace Frame; class B implements A {}",
        ),
        // The slot declares a double in its place.
        (
            "vendor/laravel/framework/F.php",
            "namespace Frame; class F {}",
        ),
        ("vendor/dep/c/C.php", "namespace Dep; trait C {}"),
        ("vendor/other/d/D.php", "namespace Other; class D {}"),
        ("app/E.php", "namespace App; class E {}"),
    ] {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, format!("<?php {code}")).unwrap();
    }
    let installed = |version: &str| {
        let packages = serde_json::json!({"packages": [
            {"name": "laravel/framework", "version": version, "install-path": "../laravel/framework", "require": {"php": "^8", "dep/c": "*"}},
            {"name": "dep/c", "install-path": "../dep/c"},
            {"name": "other/d", "install-path": "../other/d"}]});
        fs::create_dir_all(root.join("vendor/composer")).unwrap();
        fs::write(
            root.join("vendor/composer/installed.json"),
            packages.to_string(),
        )
        .unwrap();
    };
    installed("1");
    let loaded = r#"
    $loaded = static fn(): string => implode(' ',array_filter(['Frame\A','Frame\B','Frame\F','Dep\C','Other\D','App\E'],
        static fn($name) => class_exists($name,false) || interface_exists($name,false) || trait_exists($name,false)));
"#;
    let first = format!(
        "{LOADER}{loaded}{}",
        r#"
    KeptClasses::start($argv[2],$argv[4],glob($argv[2].'/tests/*Test.php'));
    if (!$pid = pcntl_fork()) {
        KeptClasses::watch($argv[3]);
        new Frame\B; trait_exists('Dep\C'); new Other\D; new App\E;
        new class {};
        eval('namespace Frame; class F {}');
        exit(0);
    }
    pcntl_waitpid($pid,$status);
    echo $loaded(),'|';
    KeptClasses::take($argv[3]);
    echo $loaded();
    KeptClasses::keep($argv[4]);
}"#
    );
    assert_eq!(
        php(&first, &[&root, &queue, &kept]),
        "|Frame\\A Frame\\B Dep\\C"
    );
    assert_eq!(fs::read_dir(&queue).unwrap().count(), 0);

    // The next run starts with them, but not after the packages changed.
    let next = format!(
        "{LOADER}{loaded}KeptClasses::start($argv[2],$argv[4],glob($argv[2].'/tests/*Test.php')); echo $loaded(); }}"
    );
    assert_eq!(
        php(&next, &[&root, &queue, &kept]),
        "Frame\\A Frame\\B Dep\\C"
    );
    // A test that doubles A needs that nobody loads it, nor what comes with it: B is an A.
    fs::create_dir(root.join("tests")).unwrap();
    for code in [
        r"Mockery::mock('overload:Frame\A');",
        "Mockery::mock('alias:'.A::class);",
        "$name = 'A'; Mockery::mock(\"overload:Frame\\\\$name\");",
    ] {
        fs::write(root.join("tests/ATest.php"), format!("<?php {code}")).unwrap();
        fs::remove_file(&kept).unwrap();
        for _ in 0..2 {
            assert_eq!(
                php(&first, &[&root, &queue, &kept]).split('|').nth(1),
                Some("Dep\\C"),
                "{code}"
            );
        }
    }
    fs::remove_file(root.join("tests/ATest.php")).unwrap();
    assert_eq!(php(&next, &[&root, &queue, &kept]), "");
    fs::remove_file(&kept).unwrap();
    php(&first, &[&root, &queue, &kept]);

    // One that can't load now stops nothing.
    fs::remove_file(root.join("vendor/laravel/framework/A.php")).unwrap();
    assert_eq!(php(&next, &[&root, &queue, &kept]), "Dep\\C");
    installed("2");
    assert_eq!(php(&next, &[&root, &queue, &kept]), "");
}

#[test]
fn only_the_wait_of_a_failed_login_goes() {
    let code = r#"
namespace Illuminate\Support {
    // As Laravel has them.
    class Sleep
    {
        public static array $said = [];
        public static array $slept = [];
        public function __construct(private int $time) {}
        public static function usleep(int $time): static { return new static($time); }
        public function __destruct() { self::$said[] = $this->time; (function () { usleep($this->time); })(); }
    }
    class Timebox
    {
        public function call(\Closure $does, int $time): void { $does(); $this->usleep($time); }
        protected function usleep(int $time): void { Sleep::usleep($time); }
    }
}
namespace Illuminate\Auth {
    use Illuminate\Support\{Sleep,Timebox};
    class SessionGuard
    {
        public function attempt(): void { (new Timebox)->call(function () {},300_000); }
        public function sleeps(): void { (new Timebox)->call(function () { Sleep::usleep(100_000); },1); }
    }
}
namespace {
    // In the place of PHP's, which this process does not have.
    function usleep(int $time): void { Illuminate\Support\Sleep::$slept[] = $time; }
    require "$argv[1]/login-wait.php";
    $waits = static function (Closure $does): string {
        $before = count(Illuminate\Support\Sleep::$slept);
        $does();
        return count(Illuminate\Support\Sleep::$slept)>$before ? 'waits ' : 'goes on ';
    };
    $guard = new Illuminate\Auth\SessionGuard;
    echo $waits($guard->attempt(...)),$waits($guard->sleeps(...)),
        $waits(fn() => (new Illuminate\Support\Timebox)->call(function () {},100_000)),
        $waits(fn() => Illuminate\Support\Sleep::usleep(100_000)),implode(' ',Illuminate\Support\Sleep::$said);
}"#;
    assert_eq!(
        php_with("disable_functions=usleep", code, &[]),
        "goes on waits waits waits 300000 100000 1 100000 100000"
    );
}
