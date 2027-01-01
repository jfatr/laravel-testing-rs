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
    *factories.php)
        mkdir -p "${last%/*}/seeders"
        printf '// %s\n' "$DB_DATABASE" > "$last"
        ;;
    *browser-app.php)
        mkdir -p "$last"
        : > "$last/app.rs"
        : > "$last/typed.rs"
        printf '{}\n' > "$last/facts.json"
        ;;
    *models.php)
        mkdir -p "$last/models"
        printf '// %s\n' "$LARAVEL_TEST_MODELS_EVENTS" > "$last/models/events.rs"
        printf '// shared\n' > "$last/models/shared.rs"
        if [ -f app/Models/Example.php ]; then
            sed 's@^@// @' app/Models/Example.php >> "$last/models/shared.rs"
        fi
        ;;
    *browser-data.php)
        target=$(sed -n 's/.*"target":"\([^"]*\)".*/\1/p' "$last")
        : > "$target/project.rs"
        printf '%s\n' '{"tests/Browser/SmokeTest.php":{"cases":[{"status":"generated","data":"php","data_reason":"fixture needs PHP"}]}}' > "$target/manifest.json"
        ;;
    *browser-schema.php)
        if [ "$2" = load ]; then
            case "$DB_DATABASE" in /*) touch "$DB_DATABASE";; esac
        fi
        ;;
    *databases.php)
        if [ "$4" = --drop-template ]; then
            printf 'retire %s at %s\n' "$3" "$DB_PORT" >> "$CALLS"
            exit 0
        fi
        [ -n "$CALLS" ] && printf 'template %s\n' "$3" >> "$CALLS"
        printf "$DATABASES"
        ;;
esac
"#;

/// Stands for `cargo test --exact NAMES`: says that it started, waits up to 3 s for the file
/// $WAIT_FOR, as a build of the dependencies does, and only then reads the tests, as rustc does.
const CARGO: &str = r#"#!/bin/sh
if [ "$1" = build ]; then
    binary="$CARGO_TARGET_DIR/debug/laravel-test-data"
    mkdir -p "${binary%/*}"
    printf '%s\n' '#!/bin/sh' 'echo ready' 'cat >/dev/null' > "$binary"
    chmod +x "$binary"
    exit 0
fi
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
    suite(base, &["rust", file])
}

fn suite(base: &Path, args: &[&str]) -> Command {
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
        .arg("suite")
        .args(args)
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
        let template = calls
            .lines()
            .find_map(|line| line.strip_prefix("template "))
            .unwrap();
        (
            said,
            calls.contains("browser-schema.php"),
            template.to_owned(),
        )
    };

    assert!(run("missing\n").1);
    assert!(!run("there\n").1);
    let (said, made, database) = run("missing\n");
    assert!(
        made && said.contains(&format!("its database {database} is gone")),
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

/// Each mode reads from one set of application inputs, with only PHP events needing new models.
#[test]
fn the_modes_share_the_application_and_see_edits() {
    use std::fs;
    use std::os::unix::fs::MetadataExt;

    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config = fs::read_to_string(base.join("laravel-testing.toml"))
        .unwrap()
        .replace("schema = \"schema.sql\"\n", "")
        + "\n[env]\nDB_CONNECTION = \"pgsql\"\n\n[browser]\n";
    write(&base.join("laravel-testing.toml"), &config);
    write(&base.join("app/tests/Browser/SmokeTest.php"), "<?php\n");
    let dump = base.join("bin/pg_dump");
    write(&dump, "#!/bin/sh\nprintf 'SELECT 1;\\n'\n");
    fs::set_permissions(&dump, fs::Permissions::from_mode(0o755)).unwrap();
    let calls = base.join("calls");
    let run = |args: &[&str], expected: &[&str]| {
        let _ = fs::remove_file(&calls);
        let output = suite(base, args)
            .env("CALLS", &calls)
            .env("DATABASES", "there\n")
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        if args[0] == "browser" {
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                !output.status.success()
                    && stderr.contains("Browser tests failed")
                    && stdout.contains("fixture needs PHP"),
                "{stdout}\n{stderr}"
            );
        } else {
            assert!(output.status.success(), "{args:?}: {stderr}");
        }
        let calls = fs::read_to_string(&calls).unwrap();
        for script in ["models.php", "browser-app.php", "factories.php"] {
            assert_eq!(
                calls.lines().filter(|called| *called == script).count(),
                usize::from(expected.contains(&script)),
                "{args:?}: {calls}"
            );
        }
    };
    let data = ["data", "true"];
    let rust = ["rust", "tests/Alpha.php"];
    let browser = ["browser", "php"];
    let all = ["models.php", "browser-app.php", "factories.php"];
    let models = ["models.php", "browser-app.php"];

    write(
        &base.join("api/src/models.rs"),
        "// belongs to the application\n",
    );
    let old = base.join(".laravel-test/browser");
    write(&old.join("inputs.version"), "old application stamp");
    write(&old.join("models/written/user.rs"), "// generated");
    write(&old.join("facts/app.rs"), "// generated");
    write(&old.join("run-php.log"), "keep the evidence");

    run(&data, &all);
    run(&rust, &models);
    run(&browser, &[]);
    for mode in [&data[..], &rust, &browser] {
        run(mode, &[]);
    }
    assert!(!old.join("models").exists());
    assert!(!old.join("facts").exists());
    assert_eq!(
        fs::read_to_string(old.join("run-php.log")).unwrap(),
        "keep the evidence"
    );
    assert_eq!(
        fs::read_to_string(base.join("api/src/models.rs")).unwrap(),
        "// belongs to the application\n"
    );

    let mut caches: Vec<_> = fs::read_dir(base.join(".laravel-test/application"))
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(caches.len(), 1);
    let cache = caches.pop().unwrap();
    let variants: Vec<_> = fs::read_dir(&cache)
        .unwrap()
        .map(|entry| entry.unwrap().path().join("models/src/models"))
        .filter(|path| path.is_dir())
        .collect();
    assert_eq!(variants.len(), 2);
    assert_eq!(
        fs::metadata(variants[0].join("shared.rs")).unwrap().ino(),
        fs::metadata(variants[1].join("shared.rs")).unwrap().ino()
    );
    assert_ne!(
        fs::read(variants[0].join("events.rs")).unwrap(),
        fs::read(variants[1].join("events.rs")).unwrap()
    );

    for (path, initial) in [
        ("database/factories/ExampleFactory.php", &browser[..]),
        ("database/seeders/ExampleSeeder.php", &rust[..]),
        ("app/Models/Example.php", &data[..]),
    ] {
        write(&base.join("app").join(path), "<?php // changed\n");
        run(initial, &all);
        if initial == data {
            run(&rust, &models);
        } else {
            run(&data, &models);
        }
        for mode in [&data[..], &rust, &browser] {
            run(mode, &[]);
        }
    }

    let shared = |index: usize| {
        fs::metadata(variants[index].join("shared.rs"))
            .unwrap()
            .ino()
    };
    assert_eq!(shared(0), shared(1));
    assert!(
        fs::read_to_string(variants[0].join("shared.rs"))
            .unwrap()
            .contains("// changed")
    );
    write(
        &base.join("app/tests/Browser/SmokeTest.php"),
        "<?php // only a test changed\n",
    );
    run(&data, &[]);
    run(&browser, &all);
    run(&rust, &[]);

    let other = config + "database = \"other_testing\"\n";
    write(&base.join("other.toml"), &other);
    let separate = ["browser", "php", "--config", "other.toml"];
    run(&separate, &all);
    run(&browser, &[]);
    run(&separate, &[]);
    let factories: Vec<_> = fs::read_dir(base.join(".laravel-test/application"))
        .unwrap()
        .filter_map(|entry| fs::read_to_string(entry.unwrap().path().join("factories.rs")).ok())
        .collect();
    assert_eq!(factories.len(), 2);
    assert_ne!(factories[0], factories[1]);

    write(
        &base.join("app/database/factories/ExampleFactory.php"),
        "<?php // another change\n",
    );
    fs::remove_file(&calls).unwrap();
    let start = |args: &[&str]| {
        suite(base, args)
            .env("CALLS", &calls)
            .env("DATABASES", "there\n")
            .spawn()
            .unwrap()
    };
    let first = start(&rust);
    let second = start(&browser);
    let first = first.wait_with_output().unwrap();
    let second = second.wait_with_output().unwrap();
    assert!(
        first.status.success(),
        "{}",
        String::from_utf8_lossy(&first.stderr)
    );
    assert!(
        String::from_utf8_lossy(&second.stderr).contains("Browser tests failed")
            && String::from_utf8_lossy(&second.stdout).contains("fixture needs PHP")
    );
    let calls = fs::read_to_string(calls).unwrap();
    for script in all {
        assert_eq!(
            calls.lines().filter(|called| *called == script).count(),
            1,
            "{calls}"
        );
    }
}

#[test]
fn facts_only_refresh_cannot_leave_previously_generated_models_current() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config_file = base.join("laravel-testing.toml");
    let config = std::fs::read_to_string(&config_file)
        .unwrap()
        .replace("schema = \"schema.sql\"\n", "");
    write(
        &config_file,
        &format!("{config}\n[browser]\ntests = [\"tests\"]\n"),
    );
    write(&base.join("rust-only.toml"), &config);
    write(&base.join("app/tests/Browser/SmokeTest.php"), "<?php\n");
    let calls = base.join("calls");
    let browser = || {
        let output = suite(base, &["browser", "php"])
            .env("CALLS", &calls)
            .output()
            .unwrap();
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("fixture needs PHP"),
            "{output:?}"
        );
    };
    browser();
    write(
        &base.join("app/app/Models/Example.php"),
        "<?php // changed model\n",
    );
    let dump = base.join("bin/pg_dump");
    write(&dump, "#!/bin/sh\nprintf 'SELECT 1;\\n'\n");
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rust = suite(
        base,
        &["rust", "tests/Alpha.php", "--config", "rust-only.toml"],
    )
    .output()
    .unwrap();
    assert!(rust.status.success(), "{rust:?}");
    std::fs::remove_file(&calls).unwrap();
    browser();
    let calls = std::fs::read_to_string(calls).unwrap();
    assert!(calls.lines().any(|line| line == "models.php"), "{calls}");
    assert!(
        calls.lines().any(|line| line == "browser-app.php"),
        "{calls}"
    );
}

#[test]
fn a_controller_edit_updates_the_browser_record_without_a_compile_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config_file = base.join("laravel-testing.toml");
    let config = std::fs::read_to_string(&config_file).unwrap() + "\n[browser]\n";
    write(&config_file, &config);
    write(&base.join("app/tests/Browser/SmokeTest.php"), "<?php\n");
    let controller = base.join("app/app/Http/Controllers/Example.php");
    write(&controller, "<?php // first\n");
    let browser = || {
        let output = suite(base, &["browser", "php"]).output().unwrap();
        assert!(
            String::from_utf8_lossy(&output.stdout).contains("fixture needs PHP"),
            "{output:?}"
        );
    };
    browser();
    let application = base.join(".laravel-test/application");
    let record = std::fs::read_dir(application)
        .unwrap()
        .flatten()
        .filter_map(|entry| std::fs::read_dir(entry.path()).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path().join("inputs.txt"))
        .find(|path| path.is_file())
        .unwrap();
    let before = std::fs::read_to_string(&record).unwrap();
    let source = base.join(".laravel-test/browser/php/tests/suite.rs");
    let code = std::fs::read_to_string(&source).unwrap();
    let setting = code
        .lines()
        .find(|line| line.contains("const INPUTS"))
        .unwrap();
    assert!(
        setting.contains("inputs.txt") && !setting.contains("include_str!"),
        "{setting}"
    );
    write(&controller, "<?php // edited\n");
    browser();
    assert_ne!(before, std::fs::read_to_string(record).unwrap());
    assert_eq!(code, std::fs::read_to_string(source).unwrap());
}

#[test]
fn suite_data_rejects_a_child_waiting_for_its_application_lock() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config_file = base.join("laravel-testing.toml");
    let config =
        std::fs::read_to_string(&config_file).unwrap() + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config_file, &config);
    let dump = base.join("bin/pg_dump");
    write(&dump, "#!/bin/sh\nprintf 'SELECT 1;\\n'\n");
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut child = suite(
        base,
        &[
            "data",
            env!("CARGO_BIN_EXE_cargo-laravel-test"),
            "suite",
            "rust",
            "tests/Alpha.php",
        ],
    )
    .env("DATABASES", "there\n")
    .spawn()
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while child.try_wait().unwrap().is_none() {
        if Instant::now() >= deadline {
            child.kill().unwrap();
            let _ = child.wait();
            panic!("nested suite command waited for the parent lock");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let output = child.wait_with_output().unwrap();
    assert!(
        !output.status.success()
            && String::from_utf8_lossy(&output.stderr)
                .contains("its parent `suite data` holds this application's lock"),
        "{output:?}"
    );
}

#[test]
fn the_next_command_removes_an_interrupted_model_stage() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let run = || {
        let output = suite_rust(base, "tests/Alpha.php").output().unwrap();
        assert!(output.status.success(), "{output:?}");
    };
    run();
    let variant = std::fs::read_dir(base.join(".laravel-test/application"))
        .unwrap()
        .flatten()
        .filter_map(|entry| std::fs::read_dir(entry.path()).ok())
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .find(|path| path.join("inputs.version").is_file())
        .unwrap();
    let stage = variant.join(".tmpAb12Cd");
    let other = variant.join(".tmp-other");
    write(&stage.join("models/half.rs"), "abandoned");
    write(&other.join("preserve"), "unrelated");
    run();
    assert!(!stage.exists());
    assert!(other.join("preserve").is_file());
}

#[test]
fn environment_changes_refresh_the_same_cache_and_retire_only_the_recorded_template() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config_file = base.join("laravel-testing.toml");
    let config =
        std::fs::read_to_string(&config_file).unwrap() + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config_file, &config);
    let dump = base.join("bin/pg_dump");
    write(&dump, "#!/bin/sh\nprintf 'SELECT 1;\\n'\n");
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o755)).unwrap();
    let calls = base.join("calls");
    let run = |port: &str| {
        let _ = std::fs::remove_file(&calls);
        let output = suite_rust(base, "tests/Alpha.php")
            .env("CALLS", &calls)
            .env("DB_PORT", port)
            .env("DATABASES", "there\n")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        std::fs::read_to_string(&calls).unwrap()
    };
    let initial = run("5432");
    let template = initial
        .lines()
        .find_map(|line| line.strip_prefix("template "))
        .unwrap();
    assert!(template.starts_with("lt_app_"));
    let caches = || {
        std::fs::read_dir(base.join(".laravel-test/application"))
            .unwrap()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| path.is_dir())
            .collect::<Vec<_>>()
    };
    let before = caches();
    assert_eq!(before.len(), 1);
    write(&base.join("app/.env.testing"), "APP_DEBUG=true\n");
    let changed = run("5432");
    assert!(
        changed.contains(&format!("template {template}\n")),
        "{changed}"
    );
    assert!(
        changed.contains("factories.php") && !changed.contains("retire "),
        "{changed}"
    );

    let unrelated = base.join(".laravel-test/application/keep");
    write(&unrelated.join("notes"), "keep");
    let changed = run("5433");
    assert!(
        changed.contains(&format!("template {template}\n")),
        "{changed}"
    );
    assert!(
        changed.contains(&format!("retire {template} at 5432\n")),
        "{changed}"
    );
    assert_eq!(
        changed
            .lines()
            .filter(|line| line.starts_with("retire "))
            .count(),
        1
    );
    assert_eq!(caches().len(), 2);
    assert!(before[0].is_dir() && unrelated.join("notes").is_file());
    let repeat = run("5433");
    assert!(
        !repeat.contains("factories.php") && !repeat.contains("retire "),
        "{repeat}"
    );
}

#[test]
fn two_rust_data_runs_can_use_the_application_at_the_same_time() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    project(base);
    let config_file = base.join("laravel-testing.toml");
    let config =
        std::fs::read_to_string(&config_file).unwrap() + "\n[env]\nDB_CONNECTION = \"pgsql\"\n";
    write(&config_file, &config);
    let dump = base.join("bin/pg_dump");
    write(&dump, "#!/bin/sh\nprintf 'SELECT 1;\\n'\n");
    std::fs::set_permissions(&dump, std::fs::Permissions::from_mode(0o755)).unwrap();
    let first = suite(
        base,
        &[
            "data", "sh", "-c",
            "touch first; for i in $(seq 100); do [ ! -f second ] || exit 0; sleep 0.05; done; exit 1",
        ],
    )
    .env("DATABASES", "there\n")
    .spawn()
    .unwrap();
    let deadline = Instant::now() + Duration::from_secs(8);
    while !base.join("first").is_file() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let second = suite(base, &["data", "touch", "second"])
        .env("DATABASES", "there\n")
        .output()
        .unwrap();
    let first = first.wait_with_output().unwrap();
    assert!(
        first.status.success() && second.status.success(),
        "{first:?}\n{second:?}"
    );
}
