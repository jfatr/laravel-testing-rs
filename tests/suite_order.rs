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
        if ($picture && $picture['case']===$case) {
            $entry = static fn(string $text): array => ['text'=>$text,'back'=>true,'value'=>base64_encode(serialize($text))];
            file_put_contents($picture['save'],json_encode(['ini precision'=>$entry($last ? '3' : '14'),'ini other'=>$entry(implode($before))]));
            if (in_array('ini precision',$picture['restore'],true)) $last = null;
        }
        echo $last ? "FAIL $case 0.1\n" : "PASS $case 0.1\n";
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
fn bisect_says_when_no_other_case_is_the_cause() {
    let project = project();
    let fails = [("FAILS", "two after nothing")];
    assert!(!project.suite(&["test"], &fails).success);
    let found = project.suite(&["bisect", "two"], &fails);
    assert!(
        found
            .text
            .ends_with("two fails alone too: no other case is the cause\n"),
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
