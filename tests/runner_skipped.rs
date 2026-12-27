#![cfg(unix)]
//! A case that is skipped while it runs ends its PHP as one that passed: the run does not fail.
use std::{fs, path::Path, process::Command};

const BATCH: &str = r#"
#![allow(dead_code, unused)]
include!("runtime.rs");
include!("batch.rs");
fn case(name: &'static str, skip: bool, caught: bool) -> Result<()> {
    let mut app = Application::start_case(name)?;
    let Text(seen) = app.call(0, vec![])? else { return Err("expected a text".into()) };
    eprintln!("SAW {name} {}", String::from_utf8(seen)?);
    if skip {
        let skipped = skip_case(text("not here"));
        if !caught {
            skipped?;
        }
        app.call(0, vec![])?;
    }
    app.finish()
}
fn main() -> Result<()> {
    run_batch(&[
        ("case_f0_0", || case("case_f0_0", false, false)),
        ("case_f0_1", || case("case_f0_1", true, false)),
        ("case_f0_2", || case("case_f0_2", true, true)),
        // Before there is an application.
        ("case_f0_3", || skip_case(text("no server"))),
        ("case_f0_4", || case("case_f0_4", false, false)),
        ("case_f0_5", || case("case_f0_5", true, false)),
    ], &[])
}
"#;

const BINDINGS: &str = r#"<?php
namespace PestRustUnit;
function invokeService(int $id, array $args): mixed
{
    static $count = 0;
    fwrite(STDERR,"\nBATCH 99\nFAIL case_f0_0 0.1\n");
    if (getenv('BREAK_AT_THE_END')) register_shutdown_function(static fn()=>exit(3));
    return (string)++$count;
}
require_once __DIR__.'/adapter.php';
"#;

// Octane is not among the vendors of this repository. The slots need only its application and its task call.
const POOL: &str = r#"<?php
namespace Laravel\Octane\Swoole { final class TaskResult { public function __construct(public mixed $result) {} } }
namespace Laravel\Octane {
    final class Worker {
        public function application() { return \Illuminate\Container\Container::getInstance(); }
        public function handleTask(\Closure $task) { return new Swoole\TaskResult($task()); }
    }
}
namespace {
    [,$autoload,$migration,$dir,$reuse] = $argv;
    require $autoload;
    Illuminate\Container\Container::setInstance(new Illuminate\Container\Container);
    require $migration.'/runner/suite.php';
    require $migration.'/unit/octane-task.php';
    require $migration.'/runner/dispatch.php';
    foreach (['s','own'] as $folder) mkdir("$dir/$folder");
    touch("$dir/s/0.lock");
    file_put_contents("$dir/boot.php",'<?php return [new Laravel\Octane\Worker,static fn()=>null,null];');
    $batches = [['index'=>0,'binary'=>"$dir/run",'bindings'=>"$dir/bindings.php",'reuse'=>$reuse==='1','record'=>"$dir/0.time"]];
    $next = static function () use (&$batches) { return array_shift($batches) ?? false; };
    exit(PestRustUnit\runPoolBatches("$dir/s",1,$next,"$dir/boot.php") ? 0 : 1);
}
"#;

// Whether the run succeeded, its output, and whether it recorded that PHP ended with an error.
fn run(base: &Path, name: &str, reuse: bool, broken: bool) -> (bool, String, bool) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let own = base.join(name);
    fs::create_dir(&own).unwrap();
    for file in ["run", "bindings.php", "adapter.php"] {
        fs::copy(base.join(file), own.join(file)).unwrap();
    }
    let mut command = Command::new("php");
    command
        .arg(base.join("pool.php"))
        .arg(root.join("php/vendor/autoload.php"))
        .arg(root.join("migration"))
        .arg(&own)
        .arg(if reuse { "1" } else { "0" })
        .env("UNIT_SUITE_QUEUE", &own)
        .env("UNIT_SUITE_TEMP", &own)
        .env("UNIT_OCTANE_SOCKETS", "1")
        .env("UNIT_OCTANE_NAMED", "1")
        .env("UNIT_OCTANE_WORKERS", "1")
        .env("UNIT_REPORT_CASES", "1");
    if broken {
        command.env("BREAK_AT_THE_END", "1");
    }
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    assert!(text.contains("BATCH 99"), "{text}");
    let records = fs::read_to_string(own.join("0.results")).unwrap();
    let verdicts: Vec<_> = records
        .lines()
        .map(|line| line.split_once(' ').unwrap().0)
        .collect();
    assert_eq!(verdicts, ["PASS", "SKIP", "PASS", "SKIP", "PASS", "SKIP"]);
    let recorded = own.join("0.time.broken").is_file();
    (output.status.success(), text, recorded)
}

#[test]
fn a_skipped_case_does_not_fail_the_run() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Short: the path of a Unix socket has at most 103 bytes.
    let dir = tempfile::Builder::new()
        .prefix("sk")
        .tempdir_in("/tmp")
        .unwrap();
    let base = dir.path().canonicalize().unwrap();
    for file in ["runtime.rs", "batch.rs", "adapter.php"] {
        fs::copy(root.join("migration/unit").join(file), base.join(file)).unwrap();
    }
    fs::write(base.join("main.rs"), BATCH).unwrap();
    fs::write(base.join("bindings.php"), BINDINGS).unwrap();
    fs::write(base.join("pool.php"), POOL).unwrap();
    let built = Command::new("rustc")
        .args(["--edition=2021", "-Awarnings", "-o"])
        .arg(base.join("run"))
        .arg(base.join("main.rs"))
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );

    for (name, reuse) in [("a", true), ("b", false)] {
        let (success, text, recorded) = run(&base, name, reuse, false);
        assert!(success && !recorded, "{text}");
        let count = |state: &str| text.lines().filter(|line| line.starts_with(state)).count();
        assert_eq!((count("PASS "), count("SKIP ")), (3, 3), "{text}");
        // The process of a shared batch goes on after a skipped case.
        let last = if reuse { "5" } else { "1" };
        assert!(text.contains(&format!("SAW case_f0_4 {last}\n")), "{text}");
    }

    // PHP that ends with an error after its cases still fails the run, which records the batch.
    let (success, text, recorded) = run(&base, "c", true, true);
    assert!(!success && recorded, "{text}");
}
