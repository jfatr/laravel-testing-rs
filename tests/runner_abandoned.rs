#![cfg(unix)]
//! A pool whose command has died, also by SIGKILL, ends the case that runs and starts no other.
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Two batches of one slot, whose cases last 20 s.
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
    sleep(20);
    exit(0);
}
require $argv[1];
$batch = ['binary'=>__DIR__.'/client','bindings'=>__FILE__,'reuse'=>true];
$batches = [['index'=>0]+$batch,['index'=>1]+$batch];
mkdir('pool');
touch('pool/0.lock');
$next = static function () use (&$batches): array|false { return array_shift($batches) ?? false; };
try {
    runPoolBatches(__DIR__.'/pool',1,$next,__DIR__.'/bootstrap.php');
} catch (\RuntimeException $error) {
    file_put_contents('ended',$error->getMessage());
}
"#;

/// The test binary, with one case.
const CLIENT: &str = r#"#!/usr/bin/env php
<?php
$socket = stream_socket_client('unix://'.getenv('UNIT_OCTANE_DIR').'/0.sock');
fwrite($socket,'keep '.getenv('UNIT_OCTANE_SUITE')." case_f0_0\n");
fgets($socket);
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

#[test]
fn a_pool_stops_when_its_command_dies() {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    std::fs::write(dir.join("pool.php"), POOL).unwrap();
    std::fs::write(
        dir.join("bootstrap.php"),
        "<?php return [null,null,null];\n",
    )
    .unwrap();
    let client = dir.join("client");
    std::fs::write(&client, CLIENT).unwrap();
    std::fs::set_permissions(&client, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut command = Command::new("sleep").arg("300").spawn().unwrap();
    let mut pool = Command::new("php")
        .current_dir(&dir)
        .arg("pool.php")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/dispatch.php"))
        .env("UNIT_SUITE_PROCESS", command.id().to_string())
        .stdout(Stdio::null())
        .process_group(0)
        .spawn()
        .unwrap();
    wait_for(&dir.join("started"));
    command.kill().unwrap();
    command.wait().unwrap();
    let killed = Instant::now();
    let ended = wait_for(&dir.join("ended"));
    pool.wait().unwrap();
    // The case would have taken 20.
    assert!(killed.elapsed() < Duration::from_secs(15));
    assert_eq!(ended, "The command of this run has ended");
    let started = std::fs::read_to_string(dir.join("started")).unwrap();
    assert_eq!(started.lines().count(), 1, "another case started");
    let running = Command::new("kill")
        .args(["-0", started.trim()])
        .stderr(Stdio::null())
        .status();
    assert!(!running.unwrap().success(), "the case goes on");
}
