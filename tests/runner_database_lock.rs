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
    $connection = new class { public function getConfig(): array { return ['host'=>['one','two'],'port'=>$GLOBALS['argv'][2]]; } };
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
    let suite = r#"{"root":"/","database":"app_testing","databases":["app_testing"],"workers":1,"pools":1,"memory":"1G","ini":[],
        "reuse_postgres":true,"parallel_prepare":false,"cached_boot":true,"fresh":[],"limits":[],"shared":[],"unprepared":true,"isolated":"fork","template":null}"#;
    std::fs::write(dir.join("suite.json"), suite).unwrap();
    let (first, said) = start(&dir, "5432");
    assert_eq!(said, "locked");
    let (second, said) = start(&dir, "5432");
    assert_eq!(said, "Another run is using the database app_testing");
    end(second);
    let (other, said) = start(&dir, "5433");
    assert_eq!(said, "locked", "another server");
    end(other);
    end(first);
    let (after, said) = start(&dir, "5432");
    assert_eq!(said, "locked");
    end(after);
}
