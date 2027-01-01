#![cfg(unix)]
//! `timeout`: the pool ends the PHP process of a case that hangs, and only that one.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// Runs one batch of one slot with a limit of 1 s. CASES: what each case of the slot does.
const POOL: &str = r#"<?php
namespace PestRustUnit;
final class Suite
{
    public static bool $sharedBatch = false;
    public static function useOwnTemporaryDirectory(): string { return sys_get_temp_dir(); }
    public static function config(): array { return ['isolated'=>'process']; }
    public static function fresh(string $case, string $directory): bool { return false; }
    public static function memoryLimit(): string { return '256M'; }
}
function serveBatch($worker, array $streams, $bindings, $context, $suite, string $case): never
{
    fwrite($streams[1],"reuse\n");
    do {
        caseClock($case);
        if ($case==='case_hangs') sleep(20);
        if ($case==='case_forks') {
            if (!pcntl_fork()) { sleep(2); file_put_contents('forked','it went on'); sleep(20); }
            pcntl_wait($status);
        }
        if ($case==='case_crashes') { echo 'half a line'; posix_kill(getmypid(),SIGSEGV); sleep(5); }
        if ($case==='case_ended') posix_kill(getmypid(),SIGTERM);
        // Its end cannot be seen on the connections: the program has them too.
        if ($case==='case_leaves') exec('sleep 20 > /dev/null 2>&1 &');
        if ($case==='case_leaves' || $case==='case_exits') register_shutdown_function(static fn()=>sleep(20));
        caseClock(null);
        fwrite($streams[1],"done $case\n");
    } while (($next = fgets($streams[0]))!==false && ($case = trim(explode(' ',$next)[2])));
    exit(0);
}
require $argv[1];
$batches = [['index'=>0,'binary'=>__DIR__.'/binary','bindings'=>__FILE__,'reuse'=>getenv('MODE')==='shared']];
mkdir('pool');
touch('pool/0.lock');
$next = static function () use (&$batches): array|false { return array_shift($batches) ?? false; };
echo json_encode(runPoolBatches(__DIR__.'/pool',1,$next,__DIR__.'/bootstrap.php',timeout:(float)(getenv('LIMIT') ?: 1)));
file_put_contents('took',intdiv(hrtime(true)-(int)file_get_contents('started'),1_000_000_000));
"#;

/// The slot's bootstrap. With MODE=private, it gives the case a PHP process of its own, which hangs.
const BOOTSTRAP: &str = r#"<?php
if (in_array('--task',$_SERVER['argv'],true)) {
    require dirname($_SERVER['argv'][0]).'/runner/clock.php';
    PestRustUnit\caseClock('case_hangs');
    if (getenv('CRASH')) posix_kill(getmypid(),SIGBUS);
    sleep(20);
}
return [null,null,static fn()=>true];
"#;

/// The test binary: each connection asks for the cases of one argument, with a pause between them that
/// is longer than the limit.
const BINARY: &str = r#"#!/usr/bin/env php
<?php
// From here: macOS can take many seconds to start a new program.
file_put_contents('started',hrtime(true));
$lines = [];
foreach (json_decode(getenv('CASES')) as $cases) {
    $socket = stream_socket_client('unix://'.getenv('UNIT_OCTANE_DIR').'/0.sock');
    foreach ($cases as $i=>$case) {
        if ($i) usleep(1_500_000);
        fwrite($socket,"keep 0 $case\n");
        if (!$i) $lines[] = trim((string)fgets($socket));
        $lines[] = trim((string)fgets($socket)) ?: 'ended';
    }
    fclose($socket);
}
file_put_contents(getenv('ANSWERS'),implode(', ',$lines));
"#;

/// What the binary was answered, and the output of the pool.
fn run(mode: &str, cases: &str) -> (String, String) {
    run_with(mode, cases, &[])
}

fn run_with(mode: &str, cases: &str, variables: &[(&str, &str)]) -> (String, String) {
    let folder = tempfile::tempdir().unwrap();
    let dir = folder.path().canonicalize().unwrap();
    std::fs::write(dir.join("pool.php"), POOL).unwrap();
    std::fs::write(dir.join("bootstrap.php"), BOOTSTRAP).unwrap();
    let binary = dir.join("binary");
    std::fs::write(&binary, BINARY).unwrap();
    std::fs::set_permissions(&binary, std::fs::Permissions::from_mode(0o755)).unwrap();
    let output = Command::new("php")
        .current_dir(&dir)
        .arg("pool.php")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/dispatch.php"))
        .env("MODE", mode)
        .env("CASES", cases)
        .env("ANSWERS", dir.join("answers"))
        .envs(variables.iter().copied())
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr).to_string();
    let took = std::fs::read_to_string(dir.join("took")).unwrap_or_default();
    assert!(
        took.parse::<u64>().is_ok_and(|took| took < 15),
        "{took} s: {errors}"
    );
    // Longer than the process that `case_forks` starts needs to write it.
    if cases.contains("case_forks") {
        std::thread::sleep(std::time::Duration::from_secs(3));
        assert!(!dir.join("forked").exists(), "what the case forked goes on");
    }
    let answers = std::fs::read_to_string(dir.join("answers")).unwrap_or_default();
    (answers, errors)
}

#[test]
fn a_shared_process_that_hangs_ends_and_the_slot_goes_on() {
    let (answers, errors) = run("shared", r#"[["case_first","case_hangs"],["case_last"]]"#);
    assert_eq!(
        answers, "reuse, done case_first, ended, reuse, done case_last",
        "{errors}"
    );
    assert_eq!(errors.matches("TIMEOUT").count(), 1, "{errors}");
    assert!(errors.contains("TIMEOUT case_hangs 1\n"), "{errors}");
    // The pool ended it, so nothing crashed.
    assert!(!errors.contains("CRASHED"), "{errors}");
}

#[test]
fn a_process_of_its_own_that_hangs_ends() {
    let (answers, errors) = run("private", r#"[["case_hangs"]]"#);
    assert_eq!(answers, "isolated, ended", "{errors}");
    assert!(errors.contains("TIMEOUT case_hangs 1\n"), "{errors}");
    // The pool ended it, so nothing crashed.
    assert!(!errors.contains("CRASHED"), "{errors}");
}

#[test]
fn what_a_late_case_forked_ends_with_it() {
    let (answers, errors) = run("shared", r#"[["case_forks"]]"#);
    assert_eq!(answers, "reuse, ended", "{errors}");
    assert!(errors.contains("TIMEOUT case_forks 1\n"), "{errors}");
}

#[test]
fn a_process_that_hangs_at_its_end_does_not_stop_the_others() {
    for case in ["case_exits", "case_leaves"] {
        let cases = format!(r#"[["{case}","case_other"],["case_last"]]"#);
        let (answers, errors) = run("shared", &cases);
        let expected = format!("reuse, done {case}, done case_other, reuse, done case_last");
        assert_eq!(answers, expected, "{errors}");
        assert!(errors.contains("TIMEOUT exit 1\n"), "{errors}");
    }
}

#[test]
fn a_process_that_dies_of_a_signal_names_it_and_its_case_every_time() {
    // `LIMIT` of a negative number: a run without a time limit.
    let (answers, errors) = run_with(
        "shared",
        r#"[["case_crashes"],["case_first","case_ended"],["case_crashes"]]"#,
        &[("LIMIT", "-1")],
    );
    assert_eq!(
        answers, "reuse, ended, reuse, done case_first, ended, reuse, ended",
        "{errors}"
    );
    let crashes = errors.matches("\nCRASHED case_crashes SIGSEGV\n").count();
    assert_eq!(crashes, 2, "{errors}");
    assert!(
        errors.contains("\nCRASHED case_ended SIGTERM\n"),
        "{errors}"
    );
}

#[test]
fn a_process_of_its_own_that_dies_of_a_signal_names_it_and_its_case() {
    let (answers, errors) = run_with("private", r#"[["case_hangs"]]"#, &[("CRASH", "1")]);
    assert_eq!(answers, "isolated, ended", "{errors}");
    assert!(errors.contains("\nCRASHED case_hangs SIGBUS\n"), "{errors}");
}
