#![cfg(unix)]
//! The warning of a PHP crash in a case that runs in a PHP process of its own.
use std::path::Path;
use std::process::Command;

/// Serves one case as a slot of the pool does, with isolated = "process".
const SLOT: &str = r#"<?php
namespace PestRustUnit;
final class Suite
{
    public static bool $sharedBatch = false;
    public static function useOwnTemporaryDirectory(): string { return sys_get_temp_dir(); }
    public static function config(): array { return ['isolated'=>'process']; }
    public static function fresh(string $case, string $directory): bool { return false; }
    public static function memoryLimit(): string { return '256M'; }
}
require $argv[1];
[$near,$far] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
fwrite($near,"keep 0 case_f0_0\n");
$pid = pcntl_fork();
if (!$pid) serveSlot($far,$far,['index'=>0,'bindings'=>__FILE__,'reuse'=>false],__DIR__.'/bootstrap.php',1);
echo json_encode(waitForSlot($pid));
"#;

/// The pool gives the case its own process, and that process crashes.
const BOOTSTRAP: &str = r#"<?php
if (in_array('--task',$_SERVER['argv'],true)) {
    posix_kill(posix_getpid(),SIGSEGV);
    sleep(5);
}
return [null,null,static fn()=>true];
"#;

#[test]
fn a_crash_of_a_private_process_names_its_signal() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("slot.php"), SLOT).unwrap();
    std::fs::write(dir.path().join("bootstrap.php"), BOOTSTRAP).unwrap();
    let dispatch = Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/dispatch.php");
    let output = Command::new("php")
        .current_dir(dir.path())
        .arg("slot.php")
        .arg(dispatch)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert_eq!(String::from_utf8_lossy(&output.stdout), "false", "{errors}");
    assert!(
        errors.contains("crashed with SIGSEGV"),
        "no warning: {errors}"
    );
}
