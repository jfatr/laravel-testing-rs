//! An application that starts without a limit of memory leaves ours in what reads it.
use std::{fs, path::Path, process::Command};

#[test]
fn what_reads_an_application_keeps_its_limit_of_memory() {
    let dir = tempfile::tempdir().unwrap();
    let write = |name: &str, code: &str| {
        let path = dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, code).unwrap();
    };
    // As little of Laravel as they ask before the file of the project.
    write(
        "vendor/autoload.php",
        r#"<?php
        namespace PhpParser { class ParserFactory {} class NodeVisitorAbstract {} }
        namespace Illuminate\Support\Facades { class DB { public static function getDefaultConnection() { return 'pgsql'; } } }
        namespace { function config($key) { return []; } }"#,
    );
    write(
        "bootstrap/app.php",
        "<?php return new class { public function make($class) { return $this; } public function bootstrap() { ini_set('memory_limit', '-1'); } };",
    );
    write(
        "boot.php",
        "<?php $GLOBALS['ended'] = null; fwrite(STDOUT, 'limit '.ini_get('memory_limit')); exit(0);",
    );
    let root = dir.path().to_str().unwrap();
    let boot = dir.path().join("boot.php");
    let boot = boot.to_str().unwrap();
    let written = dir.path().join("written");
    let written = written.to_str().unwrap();
    for (script, arguments) in [
        ("models.php", vec![root, written, "--boot", boot]),
        ("runner/factories.php", vec![root, written]),
        ("runner/browser-app.php", vec![root, written, written]),
    ] {
        let output = Command::new("php")
            .args(["-d", "auto_prepend_file=", "-d", "memory_limit=321M"])
            .arg(
                Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("migration")
                    .join(script),
            )
            .args(arguments)
            .env("LARAVEL_TEST_BOOT", boot)
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "limit 321M",
            "{script}: {output:?}"
        );
    }
}
