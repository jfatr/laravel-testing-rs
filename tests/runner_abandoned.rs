#![cfg(unix)]
//! A pool whose command has died, also by SIGKILL, ends the case that runs and starts no other.
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Two batches of one slot, whose cases last 20 s, or print a dot with MODE=dots.
const POOL: &str = r#"<?php
namespace PestRustUnit;
final class Suite
{
    public static bool $sharedBatch = false;
    public static function useOwnTemporaryDirectory(): string { return sys_get_temp_dir(); }
}
function serveBatch($worker, array $streams): never
{
    file_put_contents('started',getmypid()."\n",FILE_APPEND);
    if (getenv('MODE')==='dots') {
        echo '.';
        fwrite($streams[1],"done\n");
        exit(0);
    }
    sleep(20);
    exit(0);
}
// As Laravel does.
set_error_handler(static function (int $level, string $message): bool {
    if (error_reporting() & $level) throw new \ErrorException($message);
    return false;
});
require $argv[1];
$batch = ['binary'=>__DIR__.'/client','bindings'=>__FILE__,'reuse'=>true];
$batches = [['index'=>0]+$batch,['index'=>1]+$batch];
mkdir('pool');
touch('pool/0.lock');
$next = static function () use (&$batches): array|false { return array_shift($batches) ?? false; };
try {
    runPoolBatches(__DIR__.'/pool',1,$next,__DIR__.'/bootstrap.php');
} catch (\Throwable $error) {
    file_put_contents('ended',$error->getMessage());
}
"#;

/// The test binary, with one case.
const CLIENT: &str = r#"#!/usr/bin/env php
<?php
$socket = stream_socket_client('unix://'.getenv('UNIT_OCTANE_DIR').'/0.sock');
fwrite($socket,'keep '.getenv('UNIT_OCTANE_SUITE')." case_f0_0\n");
// The answer to the case, its result and the end of its process.
stream_get_contents($socket);
echo "PASS case_f0_0 0.1\n";
"#;

fn wait_for(path: &Path) -> String {
    let start = Instant::now();
    loop {
        if let Ok(text) = std::fs::read_to_string(path)
            && !text.is_empty()
        {
            return text;
        }
        // macOS can take many seconds to start a new program.
        assert!(start.elapsed() < Duration::from_secs(120), "no {path:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Writes the pool and its client, and starts it with its output in the file `log`.
fn start(dir: &Path, mode: &str) -> Child {
    std::fs::write(dir.join("pool.php"), POOL).unwrap();
    std::fs::write(
        dir.join("bootstrap.php"),
        "<?php return [null,null,null];\n",
    )
    .unwrap();
    let client = dir.join("client");
    std::fs::write(&client, CLIENT).unwrap();
    std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();
    let log = std::fs::File::options()
        .create_new(true)
        .append(true)
        .open(dir.join("log"))
        .unwrap();
    Command::new("php")
        .current_dir(dir)
        .arg("pool.php")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/dispatch.php"))
        .env("MODE", mode)
        .env("UNIT_SUITE_ALIVE", dir.join("alive"))
        .env("UNIT_REPORT_CASES", "1")
        .stdout(log.try_clone().unwrap())
        .stderr(log)
        .process_group(0)
        .spawn()
        .unwrap()
}

/// A command that has the lock of its run.
fn command(dir: &Path) -> Child {
    let hold =
        "$f=fopen('alive','c'); flock($f,LOCK_EX); file_put_contents('locked','1'); sleep(300);";
    let command = Command::new("php")
        .current_dir(dir)
        .args(["-r", hold])
        .spawn()
        .unwrap();
    wait_for(&dir.join("locked"));
    command
}

fn stops(lose_the_folder: bool) {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    let mut command = command(&dir);
    let mut pool = start(&dir, "slow");
    wait_for(&dir.join("started"));
    if lose_the_folder {
        std::fs::remove_dir_all(dir.join("pool")).unwrap();
    }
    // Nobody waits for it yet: it stays as a zombie.
    command.kill().unwrap();
    let killed = Instant::now();
    let ended = wait_for(&dir.join("ended"));
    pool.wait().unwrap();
    command.wait().unwrap();
    // The case would have taken 20.
    assert!(killed.elapsed() < Duration::from_secs(15));
    if !lose_the_folder {
        assert_eq!(ended, "The command of this run has ended");
    }
    let started = std::fs::read_to_string(dir.join("started")).unwrap();
    assert_eq!(started.lines().count(), 1, "another case started");
    let running = Command::new("kill")
        .args(["-0", started.trim()])
        .stderr(Stdio::null())
        .status();
    assert!(!running.unwrap().success(), "the case goes on");
}

#[test]
fn a_pool_stops_when_its_command_dies() {
    stops(false);
}

#[test]
fn its_case_ends_also_without_the_folder_of_the_run() {
    stops(true);
}

#[test]
fn what_a_case_prints_does_not_join_the_line_of_a_batch() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    let mut command = command(&dir);
    let mut pool = start(&dir, "dots");
    pool.wait().unwrap();
    command.kill().unwrap();
    command.wait().unwrap();
    let log = std::fs::read_to_string(dir.join("log")).unwrap();
    let lines: Vec<&str> = log.lines().filter(|line| !line.is_empty()).collect();
    assert_eq!(
        lines,
        [
            ".",
            "BATCH 0",
            "PASS case_f0_0 0.1",
            ".",
            "BATCH 1",
            "PASS case_f0_0 0.1"
        ]
    );
}

#[test]
fn a_process_knows_that_its_pool_has_ended() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    // The process in the middle is the pool, and ends once the slot has looked.
    let code = r#"require $argv[1];
        if ($pool = pcntl_fork()) { pcntl_waitpid($pool, $status); exit; }
        if ($slot = pcntl_fork()) { while (!is_file('looked')) usleep(1000); posix_kill(getmypid(), SIGKILL); }
        $before = PestRustUnit\orphaned();
        touch('looked');
        for ($i = 0; $i < 5000 && !PestRustUnit\orphaned(); ++$i) usleep(1000);
        file_put_contents('answer.new', json_encode([$before, PestRustUnit\orphaned()]));
        rename('answer.new', 'answer');"#;
    let status = Command::new("php")
        .current_dir(&dir)
        .args(["-r", code])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/clock.php"))
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(wait_for(&dir.join("answer")), "[false,true]");
}
