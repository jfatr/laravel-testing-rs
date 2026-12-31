#![cfg(unix)]
//! A pool loads the classes of the framework that its slots loaded, and none of the application.
use std::{fs, path::Path, process::Command};

fn php(code: &str, arguments: &[&Path]) -> String {
    let runner = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner");
    let output = Command::new("php")
        .args(["-d", "auto_prepend_file=", "-r", code])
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
            $file = "$this->root/".['Frame\A'=>'vendor/laravel/framework/A.php','Frame\B'=>'vendor/laravel/framework/B.php',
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
    $loaded = static fn(): string => implode(' ',array_filter(['Frame\A','Frame\B','Dep\C','Other\D','App\E'],
        static fn($name) => class_exists($name,false) || interface_exists($name,false) || trait_exists($name,false)));
"#;
    let first = format!(
        "{LOADER}{loaded}{}",
        r#"
    KeptClasses::start($argv[2],$argv[4]);
    if (!$pid = pcntl_fork()) {
        KeptClasses::watch($argv[3]);
        new Frame\B; trait_exists('Dep\C'); new Other\D; new App\E;
        new class {};
        exit(0);
    }
    pcntl_waitpid($pid,$status);
    echo $loaded(),'|';
    KeptClasses::take($argv[3]);
    echo $loaded();
    KeptClasses::keep($argv[2],$argv[4]);
}"#
    );
    assert_eq!(
        php(&first, &[&root, &queue, &kept]),
        "|Frame\\A Frame\\B Dep\\C"
    );
    assert_eq!(fs::read_dir(&queue).unwrap().count(), 0);

    // The next run starts with them, but not after the packages changed.
    let next = format!("{LOADER}{loaded}KeptClasses::start($argv[2],$argv[4]); echo $loaded(); }}");
    assert_eq!(
        php(&next, &[&root, &queue, &kept]),
        "Frame\\A Frame\\B Dep\\C"
    );
    installed("2");
    assert_eq!(php(&next, &[&root, &queue, &kept]), "");
}

#[test]
fn a_failed_login_does_not_wait_unless_the_project_says_so() {
    let code = r#"
namespace Illuminate\Foundation {
    class Application extends \ArrayObject {}
}
namespace {
    final class Config
    {
        public function __construct(public array $all) {}
        public function has(string $key): bool { return array_key_exists($key,$this->all); }
        public function set(string $key, mixed $value): void { $this->all[$key] = $value; }
    }
    require "$argv[1]/suite.php";
    foreach ([[],['auth.timebox_duration'=>300]] as $all) {
        $app = new Illuminate\Foundation\Application(['config'=>new Config($all)]);
        PestRustUnit\Suite::withoutLoginWait($app);
        echo $app['config']->all['auth.timebox_duration'],' ';
    }
}"#;
    assert_eq!(php(code, &[]), "0 300 ");
}
