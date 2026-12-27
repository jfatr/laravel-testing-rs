#![cfg(unix)]
//! Two runs with one database: the second one stops, and one that comes after the first goes on.
use std::io::{BufRead, BufReader, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};

/// A controller that takes the lock, says so and ends with its standard input.
const CONTROLLER: &str = r#"<?php
namespace Illuminate\Foundation { class Application extends \ArrayObject {} }
namespace {
    require $argv[1];
    umask(0077);
    if (!is_numeric($argv[2])) {
        $suite = json_decode(file_get_contents(getenv('UNIT_SUITE')),true);
        $suite['root'] = $argv[2];
        file_put_contents(getenv('UNIT_SUITE'),json_encode($suite));
    }
    $connection = new class { public function getDriverName(): string { return is_numeric($GLOBALS['argv'][2])?'pgsql':'sqlite'; }
        public function getConfig(): array { return ['host'=>['one','two'],'port'=>(int)$GLOBALS['argv'][2]]; } };
    $db = new class($connection) { public function __construct(private object $connection) {} public function connection(): object { return $this->connection; } };
    try {
        PestRustUnit\Suite::lockDatabase(new Illuminate\Foundation\Application(['db'=>$db]));
        echo "locked\n";
    } catch (RuntimeException $error) {
        echo $error->getMessage(),"\n";
    }
    fgets(STDIN);
}
"#;

fn start(dir: &Path, port: &str) -> (Child, String) {
    let run = tempfile::Builder::new().tempdir_in(dir).unwrap().keep();
    std::fs::create_dir(run.join("t")).unwrap();
    let mut child = Command::new("php")
        .arg(dir.join("controller.php"))
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/suite.php"))
        .arg(port)
        .env("UNIT_SUITE", dir.join("suite.json"))
        .env("UNIT_SUITE_TEMP", run.join("t"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut said = String::new();
    BufReader::new(child.stdout.take().unwrap())
        .read_line(&mut said)
        .unwrap();
    (child, said.trim().to_string())
}

fn end(mut child: Child) {
    writeln!(child.stdin.take().unwrap()).unwrap();
    assert!(child.wait().unwrap().success());
}

#[test]
fn a_second_run_does_not_take_the_databases_of_the_first() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    std::fs::write(dir.join("controller.php"), CONTROLLER).unwrap();
    let suite = SUITE;
    std::fs::write(dir.join("suite.json"), suite).unwrap();
    let (first, said) = start(&dir, "5432");
    assert_eq!(said, "locked");
    let (second, said) = start(&dir, "5432");
    assert_eq!(said, "Another run is using the database app_testing");
    end(second);
    let (other, said) = start(&dir, "5433");
    assert_eq!(said, "locked", "another server");
    end(other);
    let overlapping = suite
        .replace(
            r#""database":"app_testing""#,
            r#""database":"other_testing""#,
        )
        .replace(r#"["app_testing"]"#, r#"["other_testing","app_testing"]"#);
    std::fs::write(dir.join("suite.json"), overlapping).unwrap();
    let (secondary, said) = start(&dir, "5432");
    end(secondary);
    assert_eq!(said, "Another run is using the database app_testing");
    std::fs::write(dir.join("suite.json"), suite).unwrap();
    end(first);
    let (after, said) = start(&dir, "5432");
    assert_eq!(said, "locked");
    end(after);

    // Two checkouts can both use app_testing. An alias of the same file must still conflict.
    for checkout in ["one", "two"] {
        std::fs::create_dir(dir.join(checkout)).unwrap();
        std::fs::write(dir.join(checkout).join("app_testing"), []).unwrap();
    }
    std::os::unix::fs::symlink(dir.join("one/app_testing"), dir.join("two/alias_testing")).unwrap();
    std::os::unix::fs::symlink(dir.join("one/app_testing"), dir.join("one/alias_testing")).unwrap();
    let aliases = suite.replace(r#"["app_testing"]"#, r#"["app_testing","alias_testing"]"#);
    std::fs::write(dir.join("suite.json"), aliases).unwrap();
    let (first, said) = start(&dir, dir.join("one").to_str().unwrap());
    assert_eq!(said, "locked");
    std::fs::write(dir.join("suite.json"), suite).unwrap();
    let (second, said) = start(&dir, dir.join("two").to_str().unwrap());
    end(second);
    assert_eq!(said, "locked", "different SQLite files");
    std::fs::write(
        dir.join("suite.json"),
        suite.replace("app_testing", "alias_testing"),
    )
    .unwrap();
    let (alias, said) = start(&dir, dir.join("two").to_str().unwrap());
    end(alias);
    end(first);
    assert_eq!(said, "Another run is using the database alias_testing");
}

const SUITE: &str = r#"{"root":"/","database":"app_testing","databases":["app_testing"],"workers":1,"pools":1,"memory":"1G","ini":[],
        "reuse_postgres":true,"parallel_prepare":false,"cached_boot":true,"fresh":[],"limits":[],"shared":[],"unprepared":true,"isolated":"fork","template":null}"#;

#[test]
fn a_read_only_lock_still_excludes_the_other_controller() {
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    fs::write(dir.join("controller.php"), CONTROLLER).unwrap();
    fs::write(dir.join("suite.json"), SUITE).unwrap();
    let (creator, said) = start(&dir, "5432");
    end(creator);
    assert_eq!(said, "locked");
    let path = fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .find(|p| p.extension().is_some_and(|e| e == "lock"))
        .unwrap();
    let mode = path.metadata().unwrap().permissions().mode();
    fs::set_permissions(&path, Permissions::from_mode(0o444)).unwrap();
    let (first, said) = start(&dir, "5432");
    assert_eq!(said, "locked");
    let (other, said) = start(&dir, "5432");
    end(other);
    end(first);
    assert_eq!(said, "Another run is using the database app_testing");
    fs::set_permissions(&path, Permissions::from_mode(0o000)).unwrap();
    // Root can open the file even with these permissions.
    if fs::File::open(&path).is_err() {
        let (denied, said) = start(&dir, "5432");
        end(denied);
        assert_eq!(
            said,
            format!("Cannot open the lock file {}", path.display())
        );
    }
    assert_eq!(mode & 0o444, 0o444, "readable even with umask 0077");
}

#[test]
fn sqlite_memory_is_private_to_the_process() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    std::fs::write(dir.join("controller.php"), CONTROLLER).unwrap();
    std::fs::write(
        dir.join("suite.json"),
        SUITE.replace("app_testing", ":memory:"),
    )
    .unwrap();
    let (first, a) = start(&dir, dir.to_str().unwrap());
    let (second, b) = start(&dir, dir.to_str().unwrap());
    end(second);
    end(first);
    assert_eq!(a, "locked");
    assert_eq!(b, "locked");
}
