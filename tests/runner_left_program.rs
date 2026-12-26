#![cfg(unix)]
//! A case that leaves a program running does not hold its slot, its connection or its permit.
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

/// Runs one batch of one slot. MODE: `alone` gives the case its own process, `shared` a process that
/// other cases use, and `crash` ends that one badly.
const POOL: &str = r#"<?php
namespace PestRustUnit;
final class Suite
{
    public static bool $sharedBatch = false;
    public static function useOwnTemporaryDirectory(): string { return sys_get_temp_dir(); }
}
function leaveProgram(): void { exec('sleep 20 > /dev/null 2>&1 & echo $! >> '.getenv('PIDS')); }
function serveCase($worker, array $streams): never
{
    leaveProgram();
    fwrite($streams[1],"done\n");
    exit(0);
}
function serveBatch($worker, array $streams): never
{
    leaveProgram();
    if (getenv('MODE')==='crash') posix_kill(getmypid(),SIGKILL);
    fwrite($streams[1],"reuse\ndone\nready\n");
    fgets($streams[0]);
    exit(0);
}
require $argv[1];
$batches = [['index'=>0,'binary'=>__DIR__.'/binary','bindings'=>__FILE__,'reuse'=>getenv('MODE')!=='alone']];
mkdir('pool');
touch('pool/0.lock');
$next = static function () use (&$batches): array|false { return array_shift($batches) ?? false; };
echo json_encode(runPoolBatches(__DIR__.'/pool',1,$next,__DIR__.'/bootstrap.php'));
"#;

/// The test binary: asks for a case, and reads until the connection ends or it has no more cases.
const BINARY: &str = r#"#!/usr/bin/env php
<?php
$socket = stream_socket_client('unix://'.getenv('UNIT_OCTANE_DIR').'/0.sock');
fwrite($socket,"keep 0 case_f0_0\n");
$lines = [];
while (($line = fgets($socket))!==false) {
    $lines[] = trim($line);
    if ($line==="ready\n") break;
}
fclose($socket);
file_put_contents(getenv('ANSWERS'),implode(' ',$lines));
"#;

fn run(mode: &str) -> (Output, String, Duration) {
    use std::os::unix::fs::PermissionsExt;
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    std::fs::write(dir.join("pool.php"), POOL).unwrap();
    std::fs::write(
        dir.join("bootstrap.php"),
        "<?php return [null,null,null];\n",
    )
    .unwrap();
    let binary = dir.join("binary");
    std::fs::write(&binary, BINARY).unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    let start = Instant::now();
    let output = Command::new("php")
        .current_dir(&dir)
        .arg("pool.php")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/dispatch.php"))
        .env("MODE", mode)
        .env("PIDS", dir.join("pids"))
        .env("ANSWERS", dir.join("answers"))
        .output()
        .unwrap();
    let took = start.elapsed();
    let pids = std::fs::read_to_string(dir.join("pids")).unwrap();
    for pid in pids.lines() {
        // It must still run: a program that ended by itself proves nothing.
        let ended = Command::new("kill").arg(pid).status().unwrap();
        assert!(ended.success() || took > Duration::from_secs(15), "{pid}");
    }
    let answers = std::fs::read_to_string(dir.join("answers")).unwrap_or_default();
    (output, answers, took)
}

fn check(mode: &str, success: &str, answers: &str) {
    let (output, answered, took) = run(mode);
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(answered, answers, "{errors}");
    assert_eq!(String::from_utf8_lossy(&output.stdout), success, "{errors}");
    assert!(took < Duration::from_secs(10), "the slot waited {took:?}");
}

#[test]
fn a_case_alone_gives_its_slot_back() {
    check("alone", "true", "isolated done ok");
}

#[test]
fn a_shared_process_gives_its_slot_back() {
    check("shared", "true", "reuse done ready");
}

#[test]
fn the_test_binary_learns_that_a_shared_process_died() {
    check("crash", "false", "");
}

#[test]
fn a_permit_ends_with_its_case() {
    let folder = tempfile::tempdir().unwrap();
    let output = Command::new("php")
        .current_dir(folder.path())
        .args([
            "-r",
            r#"require $argv[1];
$permit = PestRustUnit\permit('.','group',1);
$program = proc_open(['sleep','20'],[1=>['file','/dev/null','w'],2=>['file','/dev/null','w']],$pipes);
PestRustUnit\release($permit);
echo json_encode(flock(fopen('group-0.lock','c'),LOCK_EX|LOCK_NB));
proc_terminate($program);"#,
        ])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/permits.php"))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8_lossy(&output.stdout),
        "true",
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
