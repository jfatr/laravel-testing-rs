//! `suite watch`: a pool loads the classes of the packages that the last run loaded, and sees when one of its
//! files has changed since it started.
use std::path::Path;
use std::process::Command;

const RUN: &str = r#"<?php
namespace PestRustUnit;
final class Suite { public static function config(): array { return ['root'=>__DIR__]; } }
spl_autoload_register(static function (string $class): void {
    foreach (['vendor','app'] as $folder) if (is_file($file=__DIR__."/$folder/$class.php")) { require $file; return; }
});
require $argv[1];
if ($argv[2]==='slot') {
    new \Used;
    new \Name;
    eval('final class Mock extends Used {}');
    $anonymous = new class extends \Used {};
    rememberClasses(__DIR__.'/classes');
    exit;
}
loadClasses(__DIR__.'/classes');
foreach (['Used','Base','Shared','Name','Other','Mock'] as $name) if (class_exists($name,false) || trait_exists($name,false)) echo "$name ";
$started = (float)(time()-100);
echo loadedBefore($started) ? 'changed' : 'same';
touch(__DIR__.'/app/Name.php');
echo loadedBefore($started) ? ' changed' : ' same';
touch(__DIR__.'/vendor/Base.php');
echo loadedBefore($started) ? ' changed' : ' same';
"#;

#[test]
fn a_pool_loads_the_classes_of_the_packages_and_not_those_of_the_application() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    for (path, text) in [
        ("run.php", RUN),
        (
            "vendor/Used.php",
            "<?php class Used extends Base { use Shared; }",
        ),
        ("vendor/Base.php", "<?php class Base {}"),
        ("vendor/Shared.php", "<?php trait Shared {}"),
        ("vendor/Other.php", "<?php class Other {}"),
        ("app/Name.php", "<?php class Name extends Used {}"),
    ] {
        let path = dir.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, text).unwrap();
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
    }
    std::fs::create_dir(dir.join("classes")).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/classes.php");
    let run = |what: &str| {
        let output = Command::new("php")
            .arg(dir.join("run.php"))
            .args([script.as_os_str(), what.as_ref()])
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&output.stdout).to_string()
            + &String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{text}");
        text
    };
    run("slot");
    run("slot");
    assert_eq!(run("pool"), "Used Base Shared same same changed");
    // A run that leaves nothing keeps what there was.
    std::fs::File::options()
        .write(true)
        .open(dir.join("vendor/Base.php"))
        .unwrap()
        .set_modified(std::time::UNIX_EPOCH)
        .unwrap();
    assert!(run("pool").starts_with("Used Base Shared same"));
}
