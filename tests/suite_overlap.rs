#![cfg(unix)]
//! `suite test` starts PHP before it translates what changed, and PHP waits for the plan of the run.
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

/// The translator and run.php are the scripts below, in the real PHP.
const PHP: &str = r#"#!/bin/sh
for argument; do last=$argument; done
case "$*" in
-l*) exit 0 ;;
*source.php*) exec "$REAL_PHP" "$BASE/translator.php" "$last" ;;
*run.php*) exec "$REAL_PHP" "$BASE/runner.php" "$last" ;;
esac
echo "unexpected php $*"; exit 1
"#;

/// Waits until run.php has started, so it ends only if the two overlap. A test file has a case for
/// each of its lines after the first.
const TRANSLATOR: &str = r#"<?php
for ($i=0;!is_file(getenv('BASE').'/booted') && getenv('WAIT');++$i) {
    if ($i>3000) exit("run.php did not start\n");
    usleep(10000);
}
if (getenv('FAIL')) exit(1);
$options = json_decode(file_get_contents($argv[1]),true);
$cases = array_map('trim',array_slice(file('tests/AlphaTest.php'),1));
$row = ['sha256'=>hash_file('sha256','tests/AlphaTest.php'),'cases'=>array_map(fn($name)=>[$name,$name],$cases),'inactive'=>[]];
file_put_contents($options['target'].'/AlphaTest.rs',implode('',array_map(fn($name)=>"pub fn $name() -> Result<()> { Ok(()) }\n",$cases)));
file_put_contents($options['target'].'/manifest.json',json_encode(['tests/AlphaTest.php'=>$row],JSON_UNESCAPED_SLASHES));
"#;

/// Waits for the plan with the runner's own code, and then passes the cases that each binary lists.
const RUNNER: &str = r#"<?php
namespace PestRustUnit;
require getenv('READY');
[,$queue] = $argv;
$base = getenv('BASE');
$workers = json_decode(file_get_contents(getenv('UNIT_SUITE')),true)['workers'];
file_put_contents("$base/booted","$workers\n",FILE_APPEND);
try {
    $plan = planned($queue);
} catch (\Throwable $error) {
    // The folder of the run is still there.
    file_put_contents("$base/ended",$error->getMessage().' '.(is_dir($queue) ? 'in time' : 'late'));
    exit(1);
}
foreach (readyBatches($plan['order'],$plan['binaries'],$queue) as $index) {
    if ($index===null) { usleep(1000); continue; }
    mkdir("$queue/$index");
    echo "BATCH $index\n";
    foreach (explode("\n",trim(shell_exec($plan['binaries'][$index].' --list'))) as $case) echo 'PASS '.strtok($case,':')." 0.1\n";
    touch("$queue/$index.time");
}
"#;

/// Writes to the path of `-o` a binary that lists the cases of the batch.
const RUSTC: &str = r#"#!/bin/sh
for argument; do case "$argument" in *.rs) source=$argument ;; esac; done
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
cases=$(grep -rhoE '"case_f[0-9]+_[0-9]+"' "$source" "$(dirname "$source")" | tr -d '"' | sort -u)
{ echo '#!/bin/sh'; for case in $cases; do echo "echo '$case: test'"; done; } > "$2"
chmod +x "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn project() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("translator.php"), TRANSLATOR);
    write(&base.join("runner.php"), RUNNER);
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\nworkers = 4\n",
    );
    std::fs::create_dir(base.join("translated")).unwrap();
    for (name, script) in [("php", PHP), ("rustc", RUSTC), ("rustfmt", "#!/bin/sh\n")] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    dir
}

/// A test file with these cases, and `suite test` over it.
fn suite_test(base: &Path, cases: &[String], environment: &[(&str, &str)]) -> (bool, String) {
    suite(base, cases, environment, &["tests/AlphaTest.php"])
}

fn suite(
    base: &Path,
    cases: &[String],
    environment: &[(&str, &str)],
    arguments: &[&str],
) -> (bool, String) {
    let php = Command::new("php")
        .args(["-r", "echo PHP_BINARY;"])
        .output()
        .unwrap();
    write(
        &base.join("app/tests/AlphaTest.php"),
        &format!("<?php\n{}\n", cases.join("\n")),
    );
    let _ = std::fs::remove_file(base.join("booted"));
    let path = std::env::var("PATH").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"))
        .current_dir(base)
        .env("PATH", format!("{}:{path}", base.join("bin").display()))
        .env("REAL_PHP", String::from_utf8(php.stdout).unwrap())
        .env("BASE", base)
        .env(
            "READY",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("migration/runner/ready.php"),
        )
        .env_remove("LARAVEL_TESTING_CODEGEN")
        .envs(environment.iter().copied())
        .args(["suite", "test"])
        .args(arguments)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stdout).to_string()
        + &String::from_utf8_lossy(&output.stderr);
    (output.status.success(), text)
}

fn cases(count: usize) -> Vec<String> {
    (0..count).map(|i| format!("does_{i}")).collect()
}

/// The processes that each run.php of the last command had.
fn booted(base: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(base.join("booted")).unwrap();
    text.lines().map(str::to_string).collect()
}

#[test]
fn php_boots_while_the_tests_are_translated_and_runs_the_new_ones() {
    let dir = project();
    let base = dir.path();
    // Nothing is known of the file yet: PHP starts once it is translated.
    let (success, text) = suite_test(base, &cases(2), &[]);
    assert!(success && text.contains("2 passed"), "{text}");

    let mut changed = cases(2);
    changed.push("does_more".into());
    let (success, text) = suite_test(base, &changed, &[("WAIT", "1")]);
    assert!(
        success && text.contains("3 passed") && text.contains("does_more"),
        "{text}"
    );
    assert_eq!(booted(base).len(), 1, "{text}");
}

#[test]
fn a_translation_that_fails_ends_the_php_that_booted() {
    let dir = project();
    let base = dir.path();
    let (success, text) = suite_test(base, &cases(2), &[]);
    assert!(success, "{text}");

    let (success, text) = suite_test(base, &cases(3), &[("WAIT", "1"), ("FAIL", "1")]);
    assert!(
        !success && text.contains("Error: The translation failed") && !text.contains("PASS"),
        "{text}"
    );
    let ended = std::fs::read_to_string(base.join("ended")).unwrap();
    assert_eq!(ended, "The command of this run has ended in time");
}

#[test]
fn a_file_with_many_more_cases_does_not_run_in_the_few_processes_that_booted() {
    let dir = project();
    let base = dir.path();
    let (success, text) = suite_test(base, &cases(1), &[]);
    assert!(success, "{text}");

    let (success, text) = suite_test(base, &cases(30), &[("WAIT", "1")]);
    assert!(success && text.contains("30 passed"), "{text}");
    assert_eq!(booted(base), ["1", "4"], "{text}");
}

/// Then PHP starts before anything is known of what will run.
#[test]
fn php_boots_while_tia_looks_for_the_tests() {
    let dir = project();
    let base = dir.path();
    let changed = base.join("changed");
    let arguments = ["--tia", "--changed", changed.to_str().unwrap()];
    write(&changed, "tests/AlphaTest.php\n");
    let (success, text) = suite(base, &cases(2), &[("WAIT", "1")], &arguments);
    assert!(success && text.contains("2 passed"), "{text}");
    assert_eq!(booted(base), ["4"], "{text}");

    write(&changed, "\n");
    let (success, text) = suite(base, &cases(2), &[], &arguments);
    assert!(
        success && text.contains("the change affects no test") && !text.contains("PASS"),
        "{text}"
    );
    let ended = std::fs::read_to_string(base.join("ended")).unwrap();
    assert_eq!(ended, "The command of this run has ended in time");
}
