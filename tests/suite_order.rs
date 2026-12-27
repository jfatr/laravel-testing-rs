#![cfg(unix)]
//! The order of a run through the binary: `--shuffle` and `--seed`, what a run keeps for `suite
//! bisect`, and two runs at once. The PHP here runs the cases that it is told to, in their order: the
//! ones of `FAILS`, such as `two after one`, fail when the other one ran before in their process.
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::Command;

/// run.php, for one worker with a process for each batch. The state that a case leaves is an ini value.
const PHP: &str = r#"<?php
$arguments = array_slice($argv,1);
while ($arguments && basename($arguments[0])!=='run.php') array_shift($arguments);
if (!$arguments) exit(0);
[,$queue] = $arguments;
usleep(1000*(int)getenv('SLOW'));
$binaries = array_slice($arguments,2);
file_put_contents(getenv('HOME').'/seeds',getenv('UNIT_SUITE_SEED')."\n",FILE_APPEND);
$fails = array_map(static fn($rule)=>explode(' after ',$rule),explode(';',getenv('FAILS') ?: 'none after none'));
$picture = getenv('UNIT_STATE') ? json_decode(file_get_contents(getenv('UNIT_STATE')),true) : null;
$status = 0;
$before = [];
foreach (json_decode(file_get_contents("$queue/order")) as $index) {
    while (!is_file($binaries[$index])) usleep(10000);
    $report = json_decode(file_get_contents(dirname($binaries[$index]).'/report.json'),true);
    $cases = is_file("$queue/cases-$index") ? file("$queue/cases-$index",FILE_IGNORE_NEW_LINES) : array_column($report['cases'],'rust');
    mkdir("$queue/$index");
    $batch = basename(dirname($binaries[$index]));
    if (!getenv('ONE_PROCESS')) $before = [];
    echo "BATCH $index\n";
    foreach ($cases as $case) {
        $name = array_column($report['cases'],'name','rust')[$case];
        file_put_contents("$queue/ran-1",(getenv('ONE_PROCESS') ? 1 : $index)." $batch $case 1000\n",FILE_APPEND);
        $last = null;
        foreach ($fails as [$victim,$other]) if ($victim===$name && ($other==='nothing' || in_array($other,$before,true))) $last = $other;
        if (getenv('PERSIST')) {
            $flag = getenv('HOME').'/left';
            if ($name==='two') touch($flag);
            if ($name==='seven' && file_exists($flag)) $last = 'left';
        }
        if (getenv('MISSING') && $before && $name==='seven') exit(2);
        if (getenv('DRAWS')) {
            require_once getenv('RUNNER').'/suite.php';
            require_once getenv('RUNNER').'/order.php';
            putenv("UNIT_SUITE_QUEUE=$queue");
            PestRustUnit\beginCase($case,dirname($binaries[$index]));
            file_put_contents(getenv('HOME').'/draws',"$name ".mt_rand()."\n",FILE_APPEND);
        }
        if (getenv('CHECK_LOCK') && str_contains($binaries[$index],'/retry/')) {
            if (getenv('REPLACE_REPORT')) file_put_contents(getenv('HOME').'/report.json','{"passed":999}');
            $lock = fopen(dirname($binaries[$index],2).'/run.lock','c');
            if (flock($lock,LOCK_EX|LOCK_NB)) file_put_contents(getenv('HOME').'/unlocked','yes');
        }
        if ($picture && $picture['case']===$case) {
            $entry = static fn(string $text): array => ['text'=>$text,'back'=>true,'value'=>base64_encode(serialize($text))];
            file_put_contents($picture['save'],json_encode(['ini precision'=>$entry($last ? '3' : '14'),'ini other'=>$entry(implode($before))]));
            if (in_array('ini precision',$picture['restore'],true)) $last = null;
        }
        $record = $last ? "FAIL $case 0.1\n" : "PASS $case 0.1\n";
        echo $record;
        file_put_contents("$queue/$index.results",$record,FILE_APPEND);
        if ($last) $status = 1;
        $before[] = $name;
    }
    touch("$queue/$index.time");
}
exit($status);
"#;

/// Writes to the path of `-o` a binary that lists the cases of the batch.
const RUSTC: &str = r#"#!/bin/sh
for argument; do case "$argument" in *.rs) source=$argument ;; esac; done
while [ $# -gt 0 ] && [ "$1" != -o ]; do shift; done
[ $# -gt 0 ] || { echo "rustc 1.0.0"; exit 0; }
cases=$(grep -rhoE '"case_f[0-9]+_[0-9]+"' "$source" "$(dirname "$source")" | tr -d '"' | sort -u)
{ echo '#!/bin/sh'; for case in $cases; do echo "echo '$case: test'"; done; } > "$2.new"
chmod +x "$2.new"
mv "$2.new" "$2"
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

struct Project {
    _folder: tempfile::TempDir,
    base: PathBuf,
}

struct Run {
    success: bool,
    text: String,
}

impl Run {
    /// The names of the cases, in the order in which they ran.
    fn order(&self) -> Vec<&str> {
        self.text
            .lines()
            .filter(|line| line.starts_with("PASS") || line.starts_with("FAIL "))
            .filter_map(|line| line.rsplit(": ").next())
            .collect()
    }
}

/// Eight cases in tests/Alpha.php, `one` to `eight`, and `nine` in tests/Beta.php.
fn project() -> Project {
    let folder = tempfile::tempdir().unwrap();
    let base = folder.path().canonicalize().unwrap();
    let names = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine",
    ];
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    let digest = {
        use sha2::Digest;
        let bytes = sha2::Sha256::digest("<?php\n");
        bytes
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>()
    };
    let mut rows = serde_json::Map::new();
    for (file, names) in [("Alpha", &names[..8]), ("Beta", &names[8..])] {
        write(&base.join(format!("app/tests/{file}.php")), "<?php\n");
        let functions: String = names
            .iter()
            .map(|name| format!("pub fn {name}() -> Result<()> {{ Ok(()) }}\n"))
            .collect();
        write(&base.join(format!("translated/{file}.rs")), &functions);
        // A case that needs its own process puts its file in another batch.
        let mode = if file == "Beta" { "isolated" } else { "none" };
        let cases: Vec<_> = names.iter().map(|name| [name, name, &mode]).collect();
        let row = serde_json::json!({"sha256": digest, "cases": cases});
        rows.insert(format!("tests/{file}.php"), row);
    }
    write(
        &base.join("translated/manifest.json"),
        &serde_json::to_string(&rows).unwrap(),
    );
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n",
    );
    let output = Command::new("php")
        .args(["-r", "echo PHP_BINARY;"])
        .output()
        .unwrap();
    let real = String::from_utf8(output.stdout).unwrap();
    write(&base.join("fake.php"), PHP);
    let php = format!("#!/bin/sh\nexec '{real}' \"$HOME/fake.php\" \"$@\"\n");
    for (name, script) in [("php", php.as_str()), ("rustc", RUSTC)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    std::fs::create_dir(base.join("tmp")).unwrap();
    Project {
        _folder: folder,
        base,
    }
}

impl Project {
    fn command(&self, arguments: &[&str], env: &[(&str, &str)]) -> Command {
        let path = std::env::var("PATH").unwrap();
        let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
        command
            .current_dir(&self.base)
            .env(
                "PATH",
                format!("{}:{path}", self.base.join("bin").display()),
            )
            .env("HOME", &self.base)
            .env("TMPDIR", self.base.join("tmp"))
            .env_remove("LARAVEL_TESTING_CODEGEN")
            .env_remove("GITHUB_STEP_SUMMARY")
            .envs(env.iter().copied())
            .arg("suite")
            .args(arguments);
        command
    }

    fn suite(&self, arguments: &[&str], env: &[(&str, &str)]) -> Run {
        let output = self.command(arguments, env).output().unwrap();
        Run {
            success: output.status.success(),
            text: String::from_utf8_lossy(&output.stdout).to_string()
                + &String::from_utf8_lossy(&output.stderr),
        }
    }

    fn left(&self) -> Vec<String> {
        std::fs::read_dir(self.base.join("tmp"))
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

#[test]
fn a_seed_repeats_the_order() {
    let project = project();
    let plain = project.suite(&["test"], &[]);
    assert!(plain.success, "{}", plain.text);
    assert!(
        plain
            .text
            .contains("Order: the longest first. Random numbers: --seed "),
        "{}",
        plain.text
    );
    let run = |seed: &str| {
        let arguments = ["test", "--shuffle", "--seed", seed, "--workers", "1"];
        project.suite(&arguments, &[])
    };
    let (first, again, other) = (run("5"), run("5"), run("6"));
    assert_eq!(first.order().len(), 9, "{}", first.text);
    assert_eq!(first.order(), again.order());
    assert_ne!(first.order(), other.order());
    assert!(
        first
            .text
            .contains("Order: shuffled. To repeat it: --shuffle --seed 5 --workers 1"),
        "{}",
        first.text
    );
    let seeds = std::fs::read_to_string(project.base.join("seeds")).unwrap();
    assert!(seeds.ends_with("\n5\n5\n6\n"), "{seeds}");
}

#[test]
fn a_retry_draws_other_numbers() {
    let project = project();
    let arguments = ["test", "--seed", "5", "--retries", "2"];
    project.suite(&arguments, &[("FAILS", "two after nothing")]);
    let seeds = std::fs::read_to_string(project.base.join("seeds")).unwrap();
    assert_eq!(seeds, "5\n6\n7\n");
}

#[test]
fn bisect_finds_the_case_and_what_it_left() {
    let project = project();
    let fails = [("FAILS", "seven after three")];
    let run = project.suite(&["test"], &fails);
    assert!(!run.success);
    // A run of other tests in between, where it passes, does not hide that one.
    assert!(project.suite(&["test", "tests/Beta.php"], &fails).success);
    let found = project.suite(&["bisect", "seven"], &fails);
    assert!(found.success, "{}", found.text);
    assert_eq!(
        found.text.lines().last().unwrap(),
        "tests/Alpha.php: seven fails after tests/Alpha.php: three, because of ini precision (14 → 3)",
        "{}",
        found.text
    );
}

#[test]
fn bisect_finds_two_cases_that_only_fail_it_in_another_process() {
    let project = project();
    let env = [("FAILS", "nine after two"), ("ONE_PROCESS", "1")];
    // Alpha first, whatever the batches take.
    let seed = (0..20).map(|seed: u32| seed.to_string()).find(|seed| {
        let run = project.suite(&["test", "--shuffle", "--seed", seed], &env);
        run.order().last() == Some(&"nine")
    });
    assert!(seed.is_some());
    let found = project.suite(&["bisect", "tests/Beta.php: nine"], &env);
    let last = found.text.lines().last().unwrap();
    assert!(
        last.starts_with("tests/Beta.php: nine fails after tests/Alpha.php: two"),
        "{}",
        found.text
    );
}

#[test]
fn bisect_does_not_rule_out_persistent_state() {
    let project = project();
    let fails = [("FAILS", "two after nothing")];
    assert!(!project.suite(&["test"], &fails).success);
    let found = project.suite(&["bisect", "two"], &fails);
    assert!(
        found
            .text
            .ends_with("two fails alone too. State from a previous run may remain\n"),
        "{}",
        found.text
    );
    let found = project.suite(&["bisect", "three"], &fails);
    assert!(
        found.text.ends_with("there is nothing to find\n"),
        "{}",
        found.text
    );
    // Two of the cases that passed have it.
    let found = project.suite(&["bisect", ": f"], &fails);
    assert!(!found.success, "{}", found.text);
    assert!(
        found
            .text
            .contains("2 cases have \": f\" in their name. Give all of one:"),
        "{}",
        found.text
    );
    // Another list of cases would repeat something else.
    let manifest = project.base.join("translated/manifest.json");
    let text = std::fs::read_to_string(&manifest).unwrap();
    std::fs::write(
        &manifest,
        text.replace(r#"["five","five""#, r#"["five","5""#),
    )
    .unwrap();
    let found = project.suite(&["bisect", "two"], &fails);
    assert!(
        !found.success && found.text.contains("The tests changed since the run of"),
        "{}",
        found.text
    );
}

#[test]
fn a_run_that_fails_leaves_no_temporary_folder() {
    let project = project();
    let run = project.suite(&["test"], &[("FAILS", "two after nothing")]);
    assert!(!run.success, "{}", run.text);
    assert_eq!(project.left(), Vec::<String>::new());
}

#[test]
fn a_second_run_waits_for_the_first_one() {
    let project = project();
    let mut first = project.command(&["test"], &[("SLOW", "1500")]);
    let mut first = first.stdout(std::process::Stdio::null()).spawn().unwrap();
    let lock = project.base.join(".laravel-test/out/run.lock");
    let started = std::time::Instant::now();
    while std::fs::File::open(&lock).is_ok_and(|file| file.try_lock().is_ok()) || !lock.exists() {
        assert!(started.elapsed().as_secs() < 60);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    // The same batch name with other cases: it would replace what the first one runs.
    let second = project.suite(&["test", "tests/Beta.php"], &[]);
    assert!(first.wait().unwrap().success());
    assert!(second.success, "{}", second.text);
    assert!(
        second.text.contains("Waiting for another run that uses"),
        "{}",
        second.text
    );
}

#[test]
fn bisect_stops_when_the_failure_survives_the_process() {
    let p = project();
    assert!(!p.suite(&["test"], &[("FAILS", "seven after two")]).success);
    let r = p.suite(&["bisect", "seven"], &[("PERSIST", "1")]);
    assert!(
        !r.success
            && r.text.contains("outlive")
            && !r.text.contains("seven fails after tests/Alpha.php: six"),
        "{}",
        r.text
    );
}

#[test]
fn bisect_stops_on_a_missing_repetition() {
    let p = project();
    assert!(!p.suite(&["test"], &[("FAILS", "seven after two")]).success);
    let r = p.suite(&["bisect", "seven"], &[("MISSING", "1")]);
    assert!(!r.success && r.text.contains("no result"), "{}", r.text);
}

#[test]
fn failed_repeats_the_same_php_draw() {
    let p = project();
    let env = [
        ("FAILS", "seven after nothing"),
        ("DRAWS", "1"),
        (
            "RUNNER",
            concat!(env!("CARGO_MANIFEST_DIR"), "/migration/runner"),
        ),
    ];
    assert!(!p.suite(&["test", "--seed", "51"], &env).success);
    let r = p.suite(&["test", "--failed", "--seed", "51"], &env);
    let draws = std::fs::read_to_string(p.base.join("draws")).unwrap();
    let draws: Vec<_> = draws.lines().filter(|s| s.starts_with("seven ")).collect();
    assert_eq!(draws.len(), 2, "{}", r.text);
    assert_eq!(draws[0], draws[1]);
}

#[test]
fn run_rejects_retries() {
    let p = project();
    let build = p.suite(&["build", "--output", "out"], &[]);
    assert!(build.success, "{}", build.text);
    let r = p.suite(&["run", "--output", "out", "--retries", "1"], &[]);
    assert!(
        !r.success && r.text.contains("--retries goes with"),
        "{}",
        r.text
    );
}

#[test]
fn pipeline_locks_the_retry_build_until_its_cases_end() {
    let p = project();
    let r = p.suite(
        &["pipeline", "--output", "out", "--retries", "1"],
        &[("FAILS", "seven after nothing"), ("CHECK_LOCK", "1")],
    );
    assert!(
        !r.success && r.text.contains("retry 1") && !p.base.join("unlocked").exists(),
        "{}",
        r.text
    );
}

#[test]
fn retry_does_not_take_counts_from_another_runs_report() {
    let p = project();
    let r = p.suite(
        &["test", "--retries", "1", "--report", "report.json"],
        &[
            ("FAILS", "seven after two"),
            ("CHECK_LOCK", "1"),
            ("REPLACE_REPORT", "1"),
        ],
    );
    assert!(r.success, "{}", r.text);
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(p.base.join("report.json")).unwrap()).unwrap();
    assert_eq!(report["passed"], 9);
}

#[test]
fn starting_a_case_does_not_mean_it_passed() {
    let p = project();
    assert!(!p.suite(&["test"], &[("MISSING", "1")]).success);
    let r = p.suite(&["bisect", "seven"], &[]);
    assert!(!r.success && !r.text.contains("It passed"), "{}", r.text);
}

#[test]
fn reports_and_orders_follow_the_umask() {
    let p = project();
    let r = p.suite(&["test", "--output", "out", "--report", "result.json"], &[]);
    assert!(r.success, "{}", r.text);
    let mode = |path: &Path| path.metadata().unwrap().permissions().mode() & 0o777;
    let expected = mode(&p.base.join("fake.php"));
    let order = std::fs::read_dir(p.base.join("out/orders"))
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    assert_eq!(
        [mode(&p.base.join("result.json")), mode(&order)],
        [expected; 2]
    );
}

#[test]
fn reporting_through_a_link_keeps_the_link() {
    let p = project();
    let link = p.base.join("link");
    let target = p.base.join("target");
    write(&target, "");
    std::os::unix::fs::symlink(&target, &link).unwrap();
    let r = p.suite(&["test", "--report", "link"], &[]);
    assert!(r.success && link.is_symlink(), "{}", r.text);
    let report: serde_json::Value =
        serde_json::from_slice(&std::fs::read(target).unwrap()).unwrap();
    assert_eq!(report["passed"], 9);
}
