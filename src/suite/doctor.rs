//! `suite init` writes the configuration of a project, and `suite doctor` checks what a run needs.
use super::{Phpunit, Suite};
use crate::process::Start;
use anyhow::{Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::Write as _;
use std::path::Path;
use std::process::Command;

/// Where `init` puts the translation.
const TESTS: &str = "tests-rust";

/// Writes `laravel-testing.toml` from what the application says of its tests. Existing files are left untouched.
pub fn init(path: &Path) -> Result<()> {
    let base = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent,
        _ => Path::new("."),
    };
    ensure!(
        !path.exists(),
        "{} exists already. `suite doctor` checks it",
        path.display()
    );
    ensure!(
        base.join("bootstrap/app.php").is_file(),
        "There is no bootstrap/app.php here: run `suite init` in the folder of the Laravel application"
    );
    let text = configuration(base)?;
    let tests = base.join(TESTS);
    if tests.try_exists()? {
        ensure!(
            !tests.is_symlink() && tests.is_dir() && fs::read_dir(&tests)?.next().is_none(),
            "Choose an empty, unlinked {TESTS} folder"
        );
    } else {
        fs::create_dir(&tests)?;
    }
    let mut config = fs::File::create_new(path)?;
    config.write_all(text.as_bytes())?;
    println!(
        "Wrote {}. Add /.laravel-test/ to .gitignore.",
        path.display()
    );
    Ok(())
}

fn configuration(root: &Path) -> Result<String> {
    let phpunit = Phpunit::read(root)?.variables();
    let files = [".env.testing", ".env", ".env.example"].map(|name| dotenv(&root.join(name)));
    // Laravel reads .env.testing instead of .env, and phpunit.xml wins over both.
    let value = |name: &str| {
        let xml = phpunit.iter().rev().find(|(key, _, _)| key == name);
        xml.map(|(_, value, _)| value.clone())
            .or_else(|| files.iter().find_map(|file| file.get(name).cloned()))
    };
    let driver = value("DB_CONNECTION").unwrap_or_else(|| "sqlite".into());
    let name = value("DB_DATABASE").unwrap_or_default();
    let database = if name.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'_')
        && (name.ends_with("_testing") || name.ends_with("_test"))
    {
        name
    } else {
        "laravel_testing".to_string()
    };
    let tests = texts(&root.join("tests"));
    let has = |words: &str| tests.iter().any(|text| text.contains(words));
    let seeder = tests.iter().find_map(|text| {
        let class = text.split("$seeder = ").nth(1)?.split("::class").next()?;
        let imported = text.lines().find_map(|line| {
            let name = line.strip_prefix("use ")?.strip_suffix(';')?;
            (name.rsplit('\\').next() == Some(class)).then(|| name.to_string())
        });
        Some(imported.unwrap_or_else(|| class.trim_start_matches('\\').to_string()))
            .filter(|class| class.contains('\\') && !class.contains(char::is_whitespace))
    });
    let committed = has("DatabaseTransactions") && !has("RefreshDatabase");
    let mut out = String::from(
        "# Written by `cargo laravel-test suite init`. Each key is in migration/SUITE.md of laravel-testing-rs.\n",
    );
    let _ = write!(
        out,
        "root = \".\"\n# Seconds that a case may take: one that waits for ever, such as for a lock of the database, fails.\ntimeout = 300\n# Only the cases that need a process of their own take one, and not the others of their files.\nsplit_isolated = true\n# The tests in Rust, to commit with the others.\ntests = {TESTS:?}\n# Check this disposable database before running tests. A template rebuild empties it.\ndatabase = {database:?}\n",
    );
    let folders: Vec<String> = ["app", "tests"]
        .into_iter()
        .filter(|folder| root.join(folder).is_dir())
        .map(|folder| format!("{folder:?}"))
        .collect();
    let helpers = if root.join("tests/Pest.php").is_file() {
        "\"tests/Pest.php\""
    } else {
        ""
    };
    let _ = write!(
        out,
        "\n[translate]\nhelpers = [{helpers}]\nsources = [{}]\npreserve_inactive = true\n# A test that has no translation runs whole in PHP, so that the suite is all here. \"skip\" leaves it to Pest.\nuntranslated = \"php\"\n",
        folders.join(", ")
    );
    if driver != "pgsql" {
        return Ok(out);
    }
    out.push_str("\n# Migrates once, and gives each worker a copy.\n[template]\n");
    if let Some(seeder) = seeder {
        let _ = writeln!(out, "seeder = {seeder:?}");
    } else if has("$seed = true") {
        out.push_str("seed = true\n");
    } else if committed {
        out.push_str(
            "# The tests use DatabaseTransactions, which starts from the rows that are there: the ones of the seeders.\nseed = true\n",
        );
    }
    Ok(out)
}

/// The PHP files directly below a folder and in its folders of helpers: enough for the test cases.
fn texts(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_symlink() {
                continue;
            }
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|end| end == "php") {
                found.extend(fs::read_to_string(path));
            }
        }
    }
    found
}

fn dotenv(path: &Path) -> BTreeMap<String, String> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (name, value) = line.trim().split_once('=')?;
            let value = value.split(" #").next().unwrap_or("").trim();
            let value = value.trim_matches(['"', '\'']);
            Some((name.trim().to_string(), value.to_string()))
        })
        .filter(|(name, _)| !name.starts_with('#'))
        .collect()
}

/// Prints what a run needs, with how to get what is missing. False: something is.
pub fn doctor(suite: &Suite) -> Result<bool> {
    let mut sound = true;
    let mut tell = |passed: Option<bool>, what: &str, fix: &str| {
        sound &= passed != Some(false);
        match passed {
            Some(true) => println!("ok       {what}"),
            Some(false) => println!("missing  {what}\n         {fix}"),
            None => println!("maybe    {what}\n         {fix}"),
        }
    };
    for tool in ["rustc", "rustfmt"] {
        let found = Command::new(tool).arg("--version").answer();
        let version = found
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string());
        tell(
            Some(version.is_some()),
            version.as_deref().unwrap_or(tool),
            "Install Rust from https://rustup.rs, with its rustfmt component",
        );
    }
    let out = Command::new("php")
        .current_dir(&suite.root)
        .envs(suite.variables())
        .envs(&suite.config.env)
        .env("APP_ENV", "testing")
        .env("DB_DATABASE", &suite.config.database)
        .args(["-d", "display_errors=stderr"])
        .arg(suite.asset("runner/doctor.php"))
        .arg(&suite.config.database)
        .stdin(std::process::Stdio::null())
        .answer_with(std::process::Stdio::inherit());
    let Ok(out) = out else {
        tell(Some(false), "php", "Put PHP 8.4 or later on PATH");
        return Ok(false);
    };
    let mut complete = false;
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        if line == "doctor completed" {
            complete = true;
            continue;
        }
        // The application can write something of its own.
        let Ok(Value::Array(check)) = serde_json::from_str(line) else {
            continue;
        };
        if let [passed, Value::String(what), Value::String(fix)] = &check[..] {
            tell(passed.as_bool(), what, fix);
        }
    }
    if !out.status.success() || !complete {
        tell(
            Some(false),
            "PHP ends without an error",
            "See what it says above",
        );
    }
    let files = suite.test_files(&[])?;
    tell(
        Some(!files.is_empty()),
        &format!("{} test files", files.len()),
        "No file ends in Test.php below tests/ or in the test suites of phpunit.xml",
    );
    let Some(first) = files.first() else {
        return Ok(false);
    };
    println!(
        "\n{}",
        if sound {
            format!(
                "Try one file: cargo laravel-test suite test '{}'",
                first.replace('\'', "'\\''")
            )
        } else {
            "The suite cannot run yet: see what is missing.".into()
        }
    );
    Ok(sound)
}

#[cfg(test)]
mod tests {
    use super::configuration;
    use std::fs;

    fn of(files: &[(&str, &str)]) -> String {
        let dir = tempfile::tempdir().unwrap();
        for (name, text) in files {
            let path = dir.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        if !dir.path().join(".env").exists() {
            fs::write(dir.path().join(".env"), "DB_CONNECTION=pgsql").unwrap();
        }
        configuration(dir.path()).unwrap()
    }

    #[test]
    fn init_rejects_non_utf8_phpunit_before_writing_files() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        fs::create_dir(base.join("bootstrap")).unwrap();
        fs::write(base.join("bootstrap/app.php"), "").unwrap();
        fs::write(base.join("phpunit.xml"), [0xff]).unwrap();
        let path = base.join("laravel-testing.toml");
        let error = super::init(&path).unwrap_err().to_string();
        assert!(error.contains("phpunit.xml") && error.contains("UTF-8"));
        assert!(!path.exists());
        assert!(!base.join(super::TESTS).exists());
    }

    #[cfg(unix)]
    #[test]
    fn init_preserves_existing_files_and_rejects_links() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path();
        fs::create_dir(base.join("bootstrap")).unwrap();
        fs::write(base.join("bootstrap/app.php"), "").unwrap();
        let path = base.join("laravel-testing.toml");
        let target = base.join("untouched");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        assert!(super::init(&path).is_err());
        assert!(!target.exists());
        fs::remove_file(&path).unwrap();
        fs::write(base.join("tests-rust/user.rs"), "important").unwrap();
        assert!(super::init(&path).is_err());
        assert!(!path.exists());
        fs::remove_file(base.join("tests-rust/user.rs")).unwrap();
        fs::write(base.join(".gitignore"), [0xff]).unwrap();
        super::init(&path).unwrap();
        assert_eq!(fs::read(base.join(".gitignore")).unwrap(), [0xff]);
        fs::write(&path, "keep").unwrap();
        assert!(super::init(&path).is_err());
        assert_eq!(fs::read_to_string(path).unwrap(), "keep");
    }

    #[test]
    fn takes_the_database_that_the_tests_use() {
        let memory = r#"<env name="DB_CONNECTION" value="sqlite"/><env name="DB_DATABASE" value=":memory:"/>"#;
        let env = "DB_CONNECTION=mysql\nDB_DATABASE=\"shop\" # local\n";
        let line = |text: String| {
            let line = text.lines().find(|line| line.starts_with("database = "));
            line.unwrap().to_string()
        };
        assert_eq!(
            line(of(&[("phpunit.xml", memory), (".env", env)])),
            r#"database = "laravel_testing""#
        );
        // Never the one of the application.
        assert_eq!(
            line(of(&[(".env", env)])),
            r#"database = "laravel_testing""#
        );
        assert_eq!(
            line(of(&[
                (".env", env),
                (".env.testing", "DB_DATABASE=shop_test")
            ])),
            r#"database = "shop_test""#
        );
        assert_eq!(
            line(of(&[(
                "phpunit.xml.dist",
                r#"<server name="DB_DATABASE" value="database/testing.sqlite"/>"#
            )])),
            r#"database = "laravel_testing""#
        );
    }

    #[test]
    fn seeds_what_the_test_case_seeds() {
        let case = "<?php\nuse Database\\Seeders\\RolesSeeder;\nclass TestCase { protected $seeder = RolesSeeder::class; }";
        assert!(
            of(&[("tests/TestCase.php", case)])
                .contains("seeder = \"Database\\\\Seeders\\\\RolesSeeder\"")
        );
        let transactions = "<?php\nuses(DatabaseTransactions::class);";
        assert!(of(&[("tests/Feature/ATest.php", transactions)]).contains("\nseed = true\n"));
        let refresh = "<?php\nuses(RefreshDatabase::class);";
        assert!(!of(&[("tests/Feature/ATest.php", refresh)]).contains("seed"));
    }

    #[test]
    fn writes_a_configuration_that_the_suite_reads() {
        let text = of(&[
            ("tests/Pest.php", "<?php"),
            ("app/Models/User.php", "<?php"),
        ]);
        let config: super::super::Config = toml::from_str(&text).unwrap();
        assert_eq!(config.translate.sources, ["app", "tests"]);
        assert!(config.template.is_some());
    }
}
