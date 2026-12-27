//! What an application reads while it boots, once for all the cases of a process.
use std::{fs, path::Path, process::Command};

// blade-icons is not among the vendors of this repository. Its two classes, as the runner uses them.
const CHECK: &str = r#"<?php
namespace BladeUI\Icons {
    final class Factory {
        public array $sets = [];
        public function all(): array { return $this->sets; }
    }
    final class IconsManifest {
        public static int $scans = 0;
        private ?array $manifest = null;
        public function getManifest(array $sets): array {
            if ($this->manifest!==null) return $this->manifest;
            ++self::$scans;
            return $this->manifest = array_map(fn ($set) => ['icon'],$sets);
        }
    }
}
namespace {
    use BladeUI\Icons\{Factory, IconsManifest};
    use Illuminate\Contracts\Console\Kernel as KernelContract;
    use Illuminate\Filesystem\Filesystem;
    use Illuminate\Foundation\Application;
    use Illuminate\Foundation\Bootstrap\BootProviders;
    use Illuminate\Foundation\Console\Kernel;
    use PestRustUnit\BootScans;

    require $argv[1];
    require $argv[2];
    $_SERVER['APP_EVENTS_CACHE'] = 'none';
    $boot = static function (bool $reuse, array $sets = ['heroicons'=>[]]): Application {
        $app = new Application(__DIR__);
        $app->singleton(KernelContract::class,Kernel::class);
        $app->instance('files',new Filesystem);
        $app->singleton(Factory::class);
        $app->singleton(IconsManifest::class);
        if ($reuse) BootScans::reuse($app);
        $app->make(Factory::class)->sets = $sets;
        $app->make(IconsManifest::class)->getManifest($app->make(Factory::class)->all());
        return $app;
    };
    $names = static fn (Application $app, string $folder): int => count($app['files']->allFiles(__DIR__."/$folder"));
    $result = [];
    BootScans::compile($boot(false));
    // What appears after the first boot is not read by the next one, but it is once the application runs.
    foreach ([0,1] as $round) {
        $app = $boot(true);
        $result[] = [$names($app,'app'),$names($app,'storage')];
        BootScans::finish($app);
        touch(__DIR__."/app/New$round.php");
        touch(__DIR__."/storage/new$round");
        $result[] = [$names($app,'app'),$app['files']::class===Filesystem::class,$app->make(IconsManifest::class)->getManifest([])];
    }
    $result[] = IconsManifest::$scans;
    try {
        BootScans::finish($boot(true,['other'=>[]]));
    } catch (\LogicException $error) {
        $result[] = $error->getMessage();
    }
    echo json_encode($result);
}
"#;

#[test]
fn an_application_that_boots_lists_each_folder_once() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    for name in ["app", "storage"] {
        fs::create_dir(folder.join(name)).unwrap();
        fs::write(folder.join(name).join("first"), "").unwrap();
    }
    let composer = r#"{"autoload":{"psr-4":{"App\\":"app/"}}}"#;
    fs::write(folder.join("composer.json"), composer).unwrap();
    let check = folder.join("check.php");
    fs::write(&check, CHECK).unwrap();
    let output = Command::new("php")
        .arg(&check)
        .arg(root.join("php/vendor/autoload.php"))
        .arg(root.join("migration/runner/scans.php"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        r#"[[1,1],[2,true,{"heroicons":["icon"]}],[1,2],[3,true,{"heroicons":["icon"]}],1,"The sets of icons are not those of the pool: set cached_boot = false"]"#
    );
}
