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
    settings_with(kept, root, "[]")
}

/// With an [ini] of the project, in JSON.
fn settings_with(kept: &Path, root: &Path, ini: &str) -> Vec<String> {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/compiled.php");
    let code = "require $argv[1]; foreach (PestRustUnit\\compiledSettings($argv[2],$argv[3],json_decode($argv[4],true)) ?? [] as $name=>$value) echo \"$name=$value\\n\";";
    let paths = [&script, kept, root].map(|path| path.to_str().unwrap());
    let printed = php(&["-r", code, paths[0], paths[1], paths[2], ini]);
    printed
        .lines()
        .flat_map(|line| ["-d".to_string(), line.to_string()])
        .collect()
}

fn run(settings: &[String], file: &Path) -> String {
    // Herd puts a script of its own before each one, and it would be compiled too.
    let mut arguments = vec!["-d", "auto_prepend_file="];
    arguments.extend(settings.iter().map(String::as_str));
    arguments.push(file.to_str().unwrap());
    php(&arguments)
}

fn compiled(folder: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        if entry.path().is_dir() {
            found.extend(compiled(&entry.path()));
        } else if entry.path().extension().is_some_and(|name| name == "bin") {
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

    // The length of the run changes the settings of OPcache, and not the folder.
    let short = settings_with(&kept, &root, r#"{"opcache.enable_cli":"0"}"#);
    assert_eq!(short, first);
    // Other packages have a folder of their own.
    fs::write(&packages, "[1]").unwrap();
    assert_ne!(settings(&kept, &root), first);
    // PHP would not start with this one.
    assert!(settings(&folder.join("a$b"), &root).is_empty());
}

/// An application with its packages, and the folder of what is compiled.
fn application() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().canonicalize().unwrap();
    let (root, kept) = (folder.join("app"), folder.join("kept"));
    fs::create_dir_all(root.join("vendor/composer")).unwrap();
    fs::write(root.join("vendor/composer/installed.json"), "[]").unwrap();
    (dir, root, kept)
}

#[test]
fn a_warning_of_the_compiler_is_there_in_every_run() {
    let (_dir, root, kept) = application();
    let (code, main) = (root.join("code.php"), root.join("main.php"));
    write(
        &code,
        "<?php while (false) { switch (0) { case 1: continue; } }",
    );
    let old = php(&["-r", "echo PHP_VERSION_ID;"]).parse::<u32>().unwrap() < 80500;
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/compiled.php");
    let package = root.join("vendor/package.php");
    write(&package, "<?php echo 'vendor ';");
    // Code outside the application, and behind links at any depth and in vendor/.
    let places = ["linked", "deep", "packages/one", "shared/src", "batch"];
    for path in places {
        let folder = root.parent().unwrap().join(path);
        fs::create_dir_all(&folder).unwrap();
        write(&folder.join("bad.php"), &fs::read_to_string(&code).unwrap());
    }
    fs::create_dir_all(root.join("app/Modules")).unwrap();
    for (target, link) in [
        ("linked", "linked"),
        ("deep", "app/Modules/Deep"),
        ("packages", "vendor/acme"),
    ] {
        let target = root.parent().unwrap().join(target);
        std::os::unix::fs::symlink(target, root.join(link)).unwrap();
    }
    write(
        &main,
        r#"<?php
        require __DIR__.'/vendor/package.php';
        set_error_handler(static fn($l,$m) => throw new ErrorException($m));
        foreach (['code.php','linked/bad.php','app/Modules/Deep/bad.php','vendor/acme/one/bad.php','../shared/src/bad.php','../batch/bad.php'] as $name) {
            try { require __DIR__.'/'.$name; echo 'loaded'; }
            catch (ErrorException $e) { echo str_contains($e->getMessage(),'continue') ? 'warning ' : 'other'; }
        }"#,
    );
    std::thread::sleep(Duration::from_millis(1100));
    for mode in ["memory", "disk"] {
        let options = php(&[
            "-r",
            r#"require $argv[1];
            $config=['root'=>$argv[2],'ini'=>[]];
            if ($argv[4]==='disk') $config['compiled']=$argv[3];
            foreach (PestRustUnit\poolSettings($config) as $key=>$value) echo "$key=$value\n";"#,
            script.to_str().unwrap(),
            root.to_str().unwrap(),
            kept.to_str().unwrap(),
            mode,
        ]);
        let mut flags = vec![
            "-d".into(),
            "opcache.enable_cli=1".into(),
            "-d".into(),
            "opcache.record_warnings=1".into(),
        ];
        flags.extend(options.lines().flat_map(|line| ["-d".into(), line.into()]));
        for _ in 0..3 {
            assert_eq!(
                run(&flags, &main),
                "vendor warning warning warning warning warning warning ",
                "{mode}"
            );
        }
    }
    // Older versions of PHP keep nothing, and a project can still turn OPcache on.
    assert_eq!(kept.exists(), !old);
    let set = php(&[
        "-r",
        r#"require $argv[1]; echo PestRustUnit\poolSettings(['root'=>$argv[2],'ini'=>['opcache.enable_cli'=>'1']])['opcache.enable_cli'];"#,
        script.to_str().unwrap(),
        root.to_str().unwrap(),
    ]);
    assert_eq!(set, "1");
}

#[test]
fn another_ini_does_not_use_what_was_compiled_without_it() {
    let (_dir, root, kept) = application();
    let code = root.join("code.php");
    write(
        &code,
        "<?php try { assert(false); echo 'not run'; } catch (AssertionError) { echo 'run'; }",
    );
    std::thread::sleep(Duration::from_millis(1100));
    for (value, printed) in [("-1", "not run"), ("1", "run"), ("-1", "not run")] {
        let ini = format!(r#"{{"zend.assertions":"{value}"}}"#);
        let mut set = settings_with(&kept, &root, &ini);
        set.extend(["-d".into(), format!("zend.assertions={value}")]);
        assert_eq!(run(&set, &code), printed);
    }
}

#[test]
fn a_folder_that_takes_the_name_of_another_is_compiled_again() {
    let (_dir, root, kept) = application();
    for (folder, text) in [("package", "one"), ("other", "two")] {
        fs::create_dir(root.join(folder)).unwrap();
        fs::create_dir(root.join(folder).join("src")).unwrap();
        let code = format!("<?php echo '{text}';");
        write(&root.join(folder).join("src/code.php"), &code);
    }
    let code = root.join("package/src/code.php");
    std::thread::sleep(Duration::from_millis(1100));
    assert_eq!(run(&settings(&kept, &root), &code), "one");
    fs::rename(root.join("package"), root.join("old")).unwrap();
    fs::rename(root.join("other"), root.join("package")).unwrap();
    assert_eq!(run(&settings(&kept, &root), &code), "two");
}

#[test]
fn runs_that_start_at_once_do_not_disturb_each_other() {
    let (_dir, root, kept) = application();
    let first = settings(&kept, &root);
    let folder = first
        .iter()
        .find_map(|value| value.strip_prefix("opcache.file_cache="))
        .unwrap();
    for _ in 0..3 {
        for n in 0..300 {
            fs::create_dir_all(Path::new(folder).join(format!("build/gone/{n}/deep"))).unwrap();
        }
        std::thread::scope(|scope| {
            for _ in 0..4 {
                scope.spawn(|| assert_eq!(settings(&kept, &root), first));
            }
        });
    }
}
