#![cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Writes nothing in each file and folder that the runner's PHP writes of the application, its last argument, and
/// the name of its script in $CALLS.
const PHP: &str = r#"#!/bin/sh
for last; do :; done
while [ "$1" = -d ]; do shift 2; done
[ -n "$CALLS" ] && echo "${1##*/}" >> "$CALLS"
case "$1" in
    *factories.php) : > "$last" ;;
    *browser-app.php) mkdir -p "$last" && : > "$last/app.rs" && : > "$last/typed.rs" ;;
    *models.php) mkdir -p "$last" ;;
    *databases.php) printf "$DATABASES" ;;
esac
"#;

/// Stands for `cargo test --exact NAMES`: says that it started, waits up to 3 s for the file
/// $WAIT_FOR, as a build of the dependencies does, and only then reads the tests, as rustc does.
const CARGO: &str = r#"#!/bin/sh
[ -n "$STARTED" ] && : > "$STARTED"
if [ -n "$WAIT_FOR" ]; then
    tries=0
    while [ ! -e "$WAIT_FOR" ] && [ $tries -lt 30 ]; do sleep 0.1; tries=$((tries + 1)); done
fi
while [ $# -gt 0 ] && [ "$1" != --exact ]; do shift; done
[ $# -gt 0 ] && shift
for name; do
    grep -q "fn $name()" tests/suite.rs || { echo "$name is not in the crate"; exit 1; }
    echo "ran $name"
done
"#;

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// A translated suite of two files, tests/Alpha.php and tests/Beta.php, with a case each.
fn project(base: &Path) {
    write(&base.join("app/bootstrap/app.php"), "<?php\n");
    write(&base.join("app/tests/Alpha.php"), "<?php\n");
    write(&base.join("app/tests/Beta.php"), "<?php\n");
    write(&base.join("translated/Alpha.rs"), "pub fn it_works() {}\n");
    write(&base.join("translated/Beta.rs"), "pub fn it_works() {}\n");
    write(
        &base.join("translated/manifest.json"),
        r#"{"tests/Alpha.php": {"cases": [["it_works", "it works"]]}, "tests/Beta.php": {"cases": [["it_works", "it works"]]}}"#,
    );
    write(
        &base.join("api/Cargo.toml"),
        "[package]\nname = \"api\"\n\n[dependencies]\nlaravel-rust = \"0.7\"\n",
    );
    write(&base.join("schema.sql"), "");
    write(
        &base.join("laravel-testing.toml"),
        "root = \"app\"\ntests = \"translated\"\ndatabase = \"app_testing\"\ncodegen = \"llvm\"\n\n[rust]\ncrate = \"api\"\ntests = [\"tests\"]\nschema = \"schema.sql\"\n",
    );
    for (name, script) in [("php", PHP), ("cargo", CARGO)] {
        let path = base.join("bin").join(name);
        write(&path, script);
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
}

fn suite_rust(base: &Path, file: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_cargo-laravel-test"));
    command
        .current_dir(base)
        .env(
            "PATH",
            format!(
                "{}:{}",
                base.join("bin").display(),
                std::env::var("PATH").unwrap()
            ),
        )
        .env_remove("LARAVEL_TESTING_CODEGEN")
        // The stub cargo writes to $STARTED: never to a path of the caller's.
        .env_remove("STARTED")
        .env_remove("WAIT_FOR")
        .env_remove("CALLS")
        .env_remove("DATABASES")
        .args(["suite", "rust", file])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

/// Two runs of different files at once: each compiles the cases it asked for.
#[test]
fn concurrent_runs_of_different_files_keep_their_cases() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let (started, second_done) = (base.join("started"), base.join("second-done"));

    let first = suite_rust(base, "tests/Alpha.php")
        .env("STARTED", &started)
        .env("WAIT_FOR", &second_done)
        .spawn()
        .unwrap();
    let limit = Instant::now() + Duration::from_secs(30);
    while !started.exists() && Instant::now() < limit {
        std::thread::sleep(Duration::from_millis(20));
    }
    let second = suite_rust(base, "tests/Beta.php").output().unwrap();
    std::fs::write(&second_done, "").unwrap();
    let first = first.wait_with_output().unwrap();

    for (output, case) in [
        (second, "ran Beta__it_works"),
        (first, "ran Alpha__it_works"),
    ] {
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains(case),
            "{stdout}{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

/// `rows` goes after the tables in the test database, and `dependencies` beside those of the crate.
#[test]
fn the_crate_has_the_rows_and_the_dependencies_of_the_configuration() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(&base.join("schema.sql"), "create table roles (name text);");
    write(
        &base.join("rows.sql"),
        "insert into roles values ('admin');",
    );
    let config = base.join("laravel-testing.toml");
    let whole = std::fs::read_to_string(&config).unwrap()
        + "rows = \"rows.sql\"\n\n[rust.dependencies]\nhex = { version = \"0.4\", default-features = false }\n";
    write(&config, &whole);

    let output = suite_rust(base, "tests/Alpha.php").output().unwrap();

    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let made =
        |name: &str| std::fs::read_to_string(base.join(".laravel-test/rust").join(name)).unwrap();
    assert_eq!(
        made("schema.sql"),
        "create table roles (name text);\ninsert into roles values ('admin');"
    );
    let workspace: toml::Table = made("Cargo.toml").parse().unwrap();
    assert_eq!(
        workspace["workspace"]["dependencies"]["hex"]["version"].as_str(),
        Some("0.4")
    );
    // The helpers are compiled in this one.
    let manifest: toml::Table = made("evaluator/Cargo.toml").parse().unwrap();
    assert_eq!(
        manifest["dependencies"]["hex"]["workspace"].as_bool(),
        Some(true)
    );
    assert_eq!(manifest["dependencies"]["serde_json"].as_str(), Some("1"));
}

/// The facts of the application come from its tests and languages too, so a change of one reads them again.
#[test]
fn a_change_of_what_the_facts_come_from_reads_them_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(
        &base.join("app/composer.json"),
        r#"{"autoload": {"psr-4": {"App\\": "app/", "Shop\\": "modules/shop"}}}"#,
    );
    let calls = base.join("calls");
    let scripts = |change: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{change}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::read_to_string(&calls).unwrap_or_default()
    };
    let read = |calls: &str| {
        ["factories.php", "models.php", "browser-app.php"]
            .iter()
            .all(|script| calls.contains(script))
    };

    assert!(read(&scripts("the first run")));
    let same = scripts("no change");
    assert!(!same.contains("factories.php"), "{same}");
    for (path, text) in [
        ("tests/Concerns/Totals.php", "<?php trait Totals {}"),
        ("tests/Concerns/Totals.php", "<?php trait Totals { }"),
        ("lang/es/validation.php", "<?php return [];"),
        ("modules/shop/Price.php", "<?php class Price {}"),
    ] {
        write(&base.join("app").join(path), text);
        let calls = scripts(path);
        assert!(read(&calls), "{path}: {calls}");
        let same = scripts(path);
        assert!(!same.contains("factories.php"), "{path}: {same}");
    }
    std::fs::remove_file(base.join("app/tests/Concerns/Totals.php")).unwrap();
    assert!(read(&scripts("a file that goes")));
    // What the configuration gives to that PHP.
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap() + "\n[env]\nAPP_LOCALE = \"es\"\n";
    write(&config, &text);
    assert!(read(&scripts("[env]")));
}

/// A change of a helper reaches the program, and not the code that every test is compiled against.
#[test]
fn a_change_of_a_helper_writes_the_tables_alone() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let home = base.join(".laravel-test/rust");
    let made = |name: &str| std::fs::read_to_string(home.join(name)).unwrap();
    let run = |text: &str| {
        write(&base.join("app/tests/Helpers.php"), text);
        let output = suite_rust(base, "tests/Alpha.php").output().unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let evaluator = ["lib", "signatures", "app", "factories"].map(|name| {
            let folder = if name == "lib" { "src/" } else { "" };
            made(&format!("evaluator/{folder}{name}.rs"))
        });
        (evaluator, made("facts.rs"))
    };

    let (evaluator, facts) = run("<?php function total($tax = 1) {}\n");
    assert!(facts.contains(r#"("total", &[("tax", "1")])"#), "{facts}");
    let (same, facts) = run("<?php function total($tax = 2) {}\n");
    assert!(facts.contains(r#"("total", &[("tax", "2")])"#), "{facts}");
    assert_eq!(evaluator, same);
}

/// The cases of `[[rust.not_applicable]]` are not in the crate, and the run says how many and why.
#[test]
fn cases_that_do_not_apply_to_rust_are_told_and_do_not_run() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let before = std::fs::read_to_string(&config).unwrap();
    let run = |entry: &str| {
        write(
            &config,
            &format!("{before}\n[[rust.not_applicable]]\n{entry}\n"),
        );
        let output = suite_rust(base, "tests").output().unwrap();
        (
            output.status.success(),
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        )
    };

    let (passed, stdout, stderr) =
        run("tests = \"tests/Alpha.php\"\nreason = \"it reads the PHP\"");
    assert!(passed, "{stdout}{stderr}");
    assert!(
        stdout.contains("Rust backend: 1 of 1 cases, 1 don't apply, compiling 1 of 2 files"),
        "{stdout}"
    );
    assert!(
        stdout.contains("- 1 of tests/Alpha.php: it reads the PHP\n"),
        "{stdout}"
    );
    assert!(
        stdout.contains("ran Beta__it_works") && !stdout.contains("Alpha__it_works"),
        "{stdout}"
    );
    let suite = std::fs::read_to_string(base.join(".laravel-test/rust/tests/suite.rs")).unwrap();
    assert!(!suite.contains("Alpha__it_works"), "{suite}");

    for (entry, error) in [
        ("tests = \"tests/Alpha.php\"", "missing field `reason`"),
        (
            "tests = \"tests/Gamma.php\"\nreason = \"it is gone\"",
            "matches no test file",
        ),
        (
            "tests = \"tests/Alpha.php\"\nname = \"it worked\"\nreason = \"it has another name\"",
            "matches no case",
        ),
    ] {
        let (passed, stdout, stderr) = run(entry);
        assert!(
            !passed && stderr.contains(error) && !stdout.contains("ran "),
            "{stdout}{stderr}"
        );
    }
}

/// Of a server, the database of the models is made again when it is gone, and what a run wrote stays when it is there.
#[test]
fn a_database_of_the_models_that_is_gone_is_made_again() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    write(&base.join("bin/pg_dump"), "#!/bin/sh\n");
    std::fs::set_permissions(
        base.join("bin/pg_dump"),
        std::fs::Permissions::from_mode(0o755),
    )
    .unwrap();
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config).unwrap() + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config, &text);
    let calls = base.join("calls");
    let run = |databases: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .env("DATABASES", databases)
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "{said}{}",
            String::from_utf8_lossy(&output.stderr)
        );
        let calls = std::fs::read_to_string(&calls).unwrap();
        assert_eq!(calls.matches("databases.php").count(), 1, "{calls}");
        (said, calls.contains("browser-schema.php"))
    };

    assert!(run("missing\n").1);
    assert!(!run("there\n").1);
    let (said, made) = run("missing\n");
    assert!(
        made && said.contains("its database app_testing_models is gone"),
        "{said}"
    );
    assert!(!run("there\n").1);
}

/// Without `[rust] schema` the tables come from the suite's database: one without any is told, with how to fill it.
#[test]
fn a_suite_database_without_tables_is_told() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = base.join("laravel-testing.toml");
    let text = std::fs::read_to_string(&config)
        .unwrap()
        .replace("schema = \"schema.sql\"\n", "")
        + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config, &text);
    for (databases, says) in [
        (
            "there\nempty\n",
            "The suite's database app_testing has no table",
        ),
        (
            "missing\nmissing\n",
            "The suite's database app_testing does not exist",
        ),
    ] {
        let output = suite_rust(base, "tests/Alpha.php")
            .env("DATABASES", databases)
            .output()
            .unwrap();
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(
            !output.status.success()
                && error.contains(says)
                && error.contains("DB_DATABASE=app_testing php artisan migrate"),
            "{error}"
        );
    }
}
