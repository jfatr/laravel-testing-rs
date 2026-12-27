#![cfg(unix)]
//! `uniqid()` in the workers: two of them never give one name, and it looks as PHP's.
use std::collections::BTreeSet;
use std::path::Path;
use std::process::Command;

#[test]
fn two_workers_never_give_one_name() {
    names(false);
}

#[test]
fn children_of_one_worker_never_give_one_name() {
    names(true);
}

fn names(same: bool) {
    let code = r#"require $argv[1];
        uniqid(); // The children inherit an open clock from the parent.
        for ($worker = 1; $worker <= 2; ++$worker) if (!pcntl_fork()) {
            putenv(getenv("SAME") ? "TEST_TOKEN=1" : "TEST_TOKEN=$worker");
            $names = [];
            for ($i = 0; $i < 3000; ++$i) $names[] = uniqid();
            file_put_contents("$worker", implode("\n", $names));
            exit;
        }
        while (pcntl_wait($status) > 0);
        echo uniqid('a-', true);"#;
    let folder = tempfile::tempdir().unwrap();
    let output = Command::new("php")
        .current_dir(folder.path())
        .env("UNIT_SUITE_QUEUE", folder.path())
        .env("SAME", if same { "1" } else { "0" })
        .args(["-d", "disable_functions=uniqid", "-r", code])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/temporary.php"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let mut names = BTreeSet::new();
    for worker in ["1", "2"] {
        let text = std::fs::read_to_string(folder.path().join(worker)).unwrap();
        for name in text.lines() {
            let hexadecimal = name.bytes().all(|byte| byte.is_ascii_hexdigit());
            assert!(name.len() == 13 && hexadecimal, "{name}");
            assert!(names.insert(name.to_string()), "{name} twice");
        }
    }
    assert_eq!(names.len(), 6000);
    // a-, the 13 digits, and 0.00000000 to 9.99999999.
    let long = String::from_utf8(output.stdout).unwrap();
    assert!(
        long.starts_with("a-") && long.len() == 25 && long.as_bytes()[16] == b'.',
        "{long}"
    );
}
