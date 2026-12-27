#![cfg(unix)]
//! What a case leaves in the PHP process that it shares does not reach the next cases.
use std::path::Path;
use std::process::Command;

/// Serves cases to a client that asks for the next one until it gets something other than `ready`.
/// argv: the task file, the cases, and what each case runs.
const PROCESS: &str = r#"<?php
namespace Laravel\Octane { class Worker { function handleTask($task) { return new Swoole\TaskResult($task()); } } }
namespace Laravel\Octane\Swoole { class TaskResult { function __construct(public $result) {} } }
namespace Illuminate\Container { class Container { static function setInstance($app) {} } }
namespace Illuminate\Support\Facades { class Facade {
    static function setFacadeApplication($app) {}
    static function clearResolvedInstances() {}
} }
namespace PestRustUnit {
    function app() { return new class { function bound($name) { return false; } }; }
    function runSession($streams) { fwrite($streams[1],(static fn()=>eval($GLOBALS['argv'][3]))()."\n"); }
    require $argv[1];
    file_put_contents('bindings.php','<?php');
    [$near,$far] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
    $pid = pcntl_fork();
    if (!$pid) {
        fclose($near);
        serveBatch(new \Laravel\Octane\Worker,[$far,$far],getcwd().'/bindings.php',null,'0','case_f0_0');
    }
    fclose($far);
    $left = (int)$argv[2];
    while (($line = fgets($near))!==false) {
        echo $line;
        if ($line!=="ready\n") continue;
        if (!--$left) break;
        fwrite($near,"keep 0 case_f0_0\n");
    }
    fclose($near);
    pcntl_waitpid($pid,$status);
    echo 'exit ',pcntl_wexitstatus($status);
}
"#;

fn serve(cases: &str, code: &str) -> String {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("process.php"), PROCESS).unwrap();
    let output = Command::new("php")
        .current_dir(dir.path())
        .args(["-d", "memory_limit=64M", "process.php"])
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/unit/octane-task.php"))
        .args([cases, code])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(errors.is_empty(), "{errors}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn a_case_finds_the_folder_and_no_error_of_the_one_before() {
    let code = "$first = $GLOBALS['first'] ??= getcwd();
        $found = json_encode([getcwd()===$first,error_get_last()]);
        chdir('/'); @file_get_contents('/missing');
        return $found;";
    assert_eq!(
        serve("2", code),
        "reuse\n[true,null]\ndone\nready\n[true,null]\ndone\nready\nexit 0"
    );
}

#[test]
fn a_process_that_keeps_memory_ends_between_two_cases() {
    let code = "$GLOBALS['kept'][] = str_repeat('x',12<<20); return count($GLOBALS['kept']);";
    assert_eq!(
        serve("9", code),
        "reuse\n1\ndone\nready\n2\ndone\nready\n3\ndone\nok\nexit 0"
    );
}

#[test]
fn a_process_with_memory_left_serves_every_case() {
    let code =
        "$used = str_repeat('x',40<<20); return $GLOBALS['case'] = ($GLOBALS['case'] ?? 0)+1;";
    assert_eq!(
        serve("4", code),
        "reuse\n1\ndone\nready\n2\ndone\nready\n3\ndone\nready\n4\ndone\nready\nexit 0"
    );
}

#[test]
fn a_case_does_not_find_the_output_buffers_of_the_one_before() {
    let code = "$level = ob_get_level(); ob_start(); echo 'lost'; ob_start(); return $level;";
    assert_eq!(
        serve("2", code),
        "reuse\n0\ndone\nready\n0\ndone\nready\nexit 0"
    );
}
