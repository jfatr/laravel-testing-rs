#![cfg(unix)]
//! The PHP that a short run keeps compiled for the next one is never that of an older file.
use std::time::{Duration, SystemTime};
use std::{fs, path::Path, path::PathBuf, process::Command};

fn php(arguments: &[&str]) -> String {
    let output = Command::new("php").args(arguments).output().unwrap();
    assert!(output.status.success(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// What run.php gives to the pools, or nothing.
fn settings(kept: &Path, root: &Path) -> Vec<String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/compiled.php");
    let code = "require $argv[1]; foreach (PestRustUnit\\compiledSettings($argv[2],$argv[3]) ?? [] as $name=>$value) echo \"$name=$value\\n\";";
    let paths = [&script, kept, root].map(|path| path.to_str().unwrap());
    let printed = php(&["-r", code, paths[0], paths[1], paths[2]]);
    printed
        .lines()
        .flat_map(|line| ["-d".to_string(), line.to_string()])
        .collect()
}

fn run(settings: &[String], file: &Path) -> String {
    let mut arguments: Vec<&str> = settings.iter().map(String::as_str).collect();
    arguments.push(file.to_str().unwrap());
    php(&arguments)
}

fn compiled(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            found.extend(compiled(&entry.path()));
        } else {
            found.push(entry.path());
        }
    }
    found
}

/// Whatever is written, the file has the same date.
fn write(file: &Path, text: &str) {
    fs::write(file, text).unwrap();
    let date = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
    let file = fs::File::options().write(true).open(file).unwrap();
    file.set_modified(date).unwrap();
}

#[test]
fn a_file_that_changes_and_keeps_its_date_is_compiled_again() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let (root, kept) = (folder.join("app"), folder.join("kept"));
    fs::create_dir_all(root.join("vendor/composer")).unwrap();
    assert!(settings(&kept, &root).is_empty(), "no packages");
    let packages = root.join("vendor/composer/installed.json");
    fs::write(&packages, "[]").unwrap();
    let (code, gone) = (root.join("code.php"), root.join("gone.php"));
    write(&code, "<?php echo 'old';");
    write(&gone, "<?php echo 'gone';");
    // The dates of the system have seconds here: what was compiled in the one of the change goes.
    std::thread::sleep(Duration::from_millis(1100));

    let first = settings(&kept, &root);
    assert_eq!(run(&first, &code), "old");
    assert_eq!(run(&first, &gone), "gone");
    assert_eq!(compiled(&kept).len(), 2);
    assert_eq!(settings(&kept, &root), first);
    assert_eq!(compiled(&kept).len(), 2, "what did not change stays");

    write(&code, "<?php echo 'new';");
    fs::remove_file(&gone).unwrap();
    assert_eq!(
        run(&first, &code),
        "old",
        "PHP alone looks only at the date"
    );
    assert_eq!(settings(&kept, &root), first);
    assert_eq!(compiled(&kept).len(), 0);
    assert_eq!(run(&first, &code), "new");

    // Other packages have a folder of their own.
    fs::write(&packages, "[1]").unwrap();
    assert_ne!(settings(&kept, &root), first);
    // PHP would not start with this one.
    assert!(settings(&folder.join("a$b"), &root).is_empty());
}
