//! `suite init` writes the configuration of a project, and `suite doctor` checks what a run needs.
use super::{Phpunit, Suite, is_test_database};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Where `init` puts the translation.
const TESTS: &str = "tests-rust";

/// Writes `laravel-testing.toml` from what the application says of its tests. It changes no other
/// file but `.gitignore`.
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
    fs::write(path, configuration(base))?;
    println!("Wrote {}", path.display());
    fs::create_dir_all(base.join(TESTS))?;
    let ignore = base.join(".gitignore");
    let mut lines = fs::read_to_string(&ignore).unwrap_or_default();
    if !lines
        .lines()
        .any(|line| line.trim().trim_matches('/') == ".laravel-test")
    {
        if !lines.is_empty() && !lines.ends_with('\n') {
            lines.push('\n');
        }
        lines.push_str("/.laravel-test/\n");
        fs::write(&ignore, lines)?;
        println!("Added /.laravel-test/ to .gitignore");
    }
    Ok(())
}

fn configuration(root: &Path) -> String {
    let phpunit = Phpunit::read(root).variables();
    let files = [".env.testing", ".env", ".env.example"].map(|name| dotenv(&root.join(name)));
    // Laravel reads .env.testing instead of .env, and phpunit.xml wins over both.
    let value = |name: &str| {
        let xml = phpunit.iter().rev().find(|(key, _, _)| key == name);
        xml.map(|(_, value, _)| value.clone())
            .or_else(|| files.iter().find_map(|file| file.get(name).cloned()))
    };
    let driver = value("DB_CONNECTION").unwrap_or_else(|| "sqlite".into());
    let name = value("DB_DATABASE").unwrap_or_default();
    let database = if is_test_database(&name) {
        name.rsplit('/').next().unwrap_or(&name).to_string()
    } else if driver == "sqlite" {
        ":memory:".into()
    } else {
        let name: String = name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        format!(
            "{}_testing",
            if name.is_empty() { "laravel" } else { &name }
        )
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
        "root = \".\"\n# Seconds that a case may take: one that waits for ever, such as for a lock of the database, fails.\ntimeout = 300\n# Only the cases that need a process of their own take one, and not the others of their files.\nsplit_isolated = true\n# The tests in Rust, to commit with the others.\ntests = {TESTS:?}\n# {}\ndatabase = {database:?}\n",
        if database == ":memory:" {
            "Each process has its own, in memory."
        } else {
            "The runner empties it, and gives each worker a copy."
        }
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
    out
}

/// The PHP files directly below a folder and in its folders of helpers: enough for the test cases.
fn texts(folder: &Path) -> Vec<String> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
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
        let found = Command::new(tool).arg("--version").output();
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
        .stderr(std::process::Stdio::inherit())
        .output();
    let Ok(out) = out else {
        tell(Some(false), "php", "Put PHP 8.4 or later on PATH");
        return Ok(false);
    };
    for line in String::from_utf8_lossy(&out.stdout).lines() {
        // The application can write something of its own.
        let Ok(Value::Array(check)) = serde_json::from_str(line) else {
            continue;
        };
        if let [passed, Value::String(what), Value::String(fix)] = &check[..] {
            tell(passed.as_bool(), what, fix);
        }
    }
    if !out.status.success() {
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
    let first = files.first().context("a test file")?;
    println!(
        "\n{}",
        if sound {
            format!("Try one file: cargo laravel-test suite test {first}")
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
        configuration(dir.path())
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
            r#"database = ":memory:""#
        );
        // Never the one of the application.
        assert_eq!(line(of(&[(".env", env)])), r#"database = "shop_testing""#);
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
            r#"database = "testing.sqlite""#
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
