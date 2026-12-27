#![cfg(unix)]
//! `split_isolated`: in one batch, a case that changes its whole process runs alone and the others
//! share one. The channel, the pool and the PHP of each case are the runner's own.
use std::{fs, path::Path, process::Command};

// The real runtime. Cases 1 and 3 change the process: each reads the php.ini value it finds, and
// then sets another one, which nothing puts back. The others keep a count in a static, so they tell which process they ran in.
const BATCH: &str = r#"
#![allow(dead_code, unused)]
include!("runtime.rs");
include!("batch.rs");
fn case(name: &'static str, alone: bool) -> Result<()> {
    assert_eq!(STRICT.get(), alone);
    let forget = std::env::var_os("FORGET_ISOLATED").is_some();
    let mut app = if alone && !forget { Application::start_isolated(name)? } else { Application::start_case(name)? };
    let seen = app.call(alone as usize, vec![])?;
    let Text(seen) = seen else { return Err("expected a text".into()) };
    eprintln!("SAW {name} {}", String::from_utf8(seen)?);
    app.finish()
}
fn main() -> Result<()> {
    run_suite_batch(&[
        ("case_f0_0", false, || case("case_f0_0", false)),
        ("case_f0_1", true, || case("case_f0_1", true)),
        ("case_f0_2", false, || case("case_f0_2", false)),
        ("case_f0_3", true, || case("case_f0_3", true)),
        ("case_f0_4", false, || case("case_f0_4", false)),
        ("case_f0_5", false, || case("case_f0_5", false)),
    ], &[])
}
"#;

const BINDINGS: &str = r#"<?php
namespace PestRustUnit;
function invokeService(int $id, array $args): mixed
{
    static $count = 0;
    $seen = ini_get('precision').' '.++$count;
    if ($id===1) ini_set('precision','5');
    return $seen;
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
    [,$autoload,$migration,$dir,$alone] = $argv;
    require $autoload;
    ini_set('precision','14');
    Illuminate\Container\Container::setInstance(new Illuminate\Container\Container);
    require $migration.'/runner/suite.php';
    require $migration.'/unit/octane-task.php';
    require $migration.'/runner/dispatch.php';
    foreach (['s','own'] as $folder) mkdir("$dir/$folder");
    touch("$dir/s/0.lock");
    file_put_contents("$dir/boot.php",'<?php return [new Laravel\Octane\Worker,static fn()=>null,null];');
    $batches = [['index'=>0,'binary'=>"$dir/run",'bindings'=>"$dir/bindings.php",'reuse'=>true,
        'alone'=>array_fill_keys(json_decode($alone,true),true)]];
    $next = static function () use (&$batches) { return array_shift($batches) ?? false; };
    exit(PestRustUnit\runPoolBatches("$dir/s",1,$next,"$dir/boot.php") ? 0 : 1);
}
"#;

fn run(dir: &Path, name: &str, alone: &str, forget: bool, details: bool) -> (bool, String) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    // Short: the path of a Unix socket has at most 103 bytes.
    let own = dir.join(name);
    fs::create_dir(&own).unwrap();
    for file in ["run", "bindings.php", "adapter.php"] {
        fs::copy(dir.join(file), own.join(file)).unwrap();
    }
    let mut command = Command::new("php");
    command
        .arg(dir.join("pool.php"))
        .arg(root.join("php/vendor/autoload.php"))
        .arg(root.join("migration"))
        .arg(&own)
        .arg(alone)
        .env("UNIT_SUITE_TEMP", &own)
        .env("UNIT_OCTANE_SOCKETS", "1")
        .env("UNIT_OCTANE_NAMED", "1")
        .env("UNIT_OCTANE_WORKERS", "1")
        .env("UNIT_REPORT_CASES", "1")
        .env("UNIT_SUITE_DETAILS", if details { "1" } else { "0" });
    if forget {
        command.env("FORGET_ISOLATED", "1");
    }
    let output = command.output().unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    (output.status.success(), text)
}

// What each case saw: the php.ini value, and how many cases its process had served.
fn saw(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().filter(|l| l.starts_with("SAW ")).collect();
    lines.sort_unstable();
    lines
}

#[test]
fn a_case_that_changes_its_process_runs_alone_in_a_shared_batch() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::Builder::new()
        .prefix("si")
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

    // Every case finds the value of the pool, and only cases 4 and 5 meet in a process.
    let (success, text) = run(&base, "a", r#"["case_f0_1","case_f0_3"]"#, false, false);
    assert!(success, "{text}");
    let clean: Vec<bool> = saw(&text).iter().map(|l| l.contains(" 14 ")).collect();
    assert_eq!(clean, [true; 6], "{text}");
    assert!(saw(&text)[5].contains(" 14 2"), "{text}");
    assert!(saw(&text)[4].contains(" 14 1"), "{text}");

    // The same change in a process that other cases use is refused, and the run fails.
    let (success, text) = run(
        &base,
        "redacted",
        r#"["case_f0_1","case_f0_3"]"#,
        true,
        false,
    );
    assert!(!success && text.contains("LogicException"), "{text}");
    assert!(text.contains("run suite test FILE"), "{text}");
    assert!(!text.contains("needs a process of its own"), "{text}");

    let (success, text) = run(&base, "b", r#"["case_f0_1","case_f0_3"]"#, true, true);
    assert!(!success, "{text}");
    assert!(
        text.contains("case_f0_1 needs a process of its own"),
        "{text}"
    );
    assert!(saw(&text).iter().all(|l| l.contains(" 14 ")), "{text}");
}
