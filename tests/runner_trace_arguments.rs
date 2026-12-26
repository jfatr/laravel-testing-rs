#![cfg(unix)]
//! The values that Rust sends to PHP stay out of the arguments of the runner's own frames.
use std::{fs, path::Path, process::Command};

// A session with one step, Reporter::report('the-secret'), sent as Rust sends it. An error reporter,
// such as Sentry, sends the arguments of every frame, and an application only hides those it knows.
const SESSION: &str = r#"<?php
namespace {
    final class Reporter
    {
        public static function report(string $value): bool
        {
            foreach ((new RuntimeException)->getTrace() as $frame) {
                if (($frame['class'] ?? null)===self::class) $own = $frame['args'];
                elseif (str_contains(print_r($frame['args'] ?? [],true),'the-secret')) $leaks[] = $frame['function'];
            }
            fwrite(STDERR,json_encode([$own,$leaks ?? []]));
            return true;
        }
    }
}
namespace PestRustUnit {
    [,$autoload,$adapter] = $argv;
    require $autoload;
    require $adapter;
    [$near,$far] = stream_socket_pair(STREAM_PF_UNIX,STREAM_SOCK_STREAM,0);
    fwrite($near,((1<<62)+20).' s'.bin2hex("\\Reporter::report(\1)")." t uthe-secret\nfinish\n");
    runSession([$far,$far],new \stdClass,true);
}
"#;

#[test]
fn the_runner_hides_the_values_of_a_step_from_its_traces() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("session.php"), SESSION).unwrap();
    let output = Command::new("php")
        .args(["-d", "zend.exception_ignore_args=0"])
        .arg(dir.path().join("session.php"))
        .arg(root.join("php/vendor/autoload.php"))
        .arg(root.join("migration/unit/adapter.php"))
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    // The method itself has its argument, as in Pest.
    assert!(text.contains(r#"[["the-secret"],[]]"#), "{text}");
}
