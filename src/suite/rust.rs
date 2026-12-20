//! `suite rust`: the translated tests of `[rust] tests`, run against the application in Rust.
//!
//! The test files stay the ones that PHP runs. This writes a Cargo crate in
//! `.laravel-test/rust/` with the runtime, `backend.rs` (which answers their steps with the
//! application in Rust), the factories generated from the PHP ones, the project's Rust helpers and
//! the selected files, and runs it with `cargo test`.
use super::{Suite, workers};
use crate::source;
use anyhow::{Context, Result, bail, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backend {
    /// The application in Rust: its crate, relative to the configuration. Its library is `app`.
    #[serde(rename = "crate")]
    krate: PathBuf,
    /// The function that returns its test application's builder.
    #[serde(default = "application")]
    application: String,
    /// Rust versions of the PHP test helpers that the cases call: a file with
    /// `pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)>`.
    helpers: Option<PathBuf>,
    /// The test files and folders whose cases run against it.
    pub(super) tests: Vec<String>,
    /// Only the cases whose Rust test name (`InvoiceSearchTest__it_finds_…`) contains one of these.
    #[serde(default)]
    cases: Vec<String>,
    /// The environment of its test application, such as DATABASE_URL.
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// The schema of its test database as SQL. By default, `pg_dump --schema-only` of the suite's
    /// PHP test database, with the connection of the application's .env.testing or .env.
    schema: Option<PathBuf>,
}

/// The generated crate's library: the migrations, which only a new schema recompiles.
const LIB: &str = "//! Written by `cargo laravel-test suite rust`: the test database's migrations. laravel-rust rebuilds\n//! its test databases when the crate that registers them recompiles, so they live apart from the\n//! tests, which change on each translation.\nlaravel::db::migrations!(pub fn schema = \"migrations\");\n";

/// The generated crate's build script.
const BUILD: &str = r#"fn main() {
    println!("cargo:rustc-cfg=rust_backend");
    println!("cargo::rustc-check-cfg=cfg(rust_backend)");
    println!("cargo::rustc-check-cfg=cfg(unit_runtime)");
    // Without it, any change to the tests reruns this script and recompiles the library, whose
    // migrations then rebuild every test database.
    println!("cargo::rerun-if-changed=build.rs");
}
"#;

/// What the cases run besides the PHP application: the application in Rust, its helpers and its
/// schema. The PHP path's impact map does not know them, so TIA runs every case when one changes.
pub(super) fn inputs(suite: &Suite) -> Vec<PathBuf> {
    let Some(backend) = suite.config.rust.as_ref() else { return Vec::new() };
    let mut paths = vec![suite.resolve(&backend.krate)];
    paths.extend(backend.helpers.iter().map(|path| suite.resolve(path)));
    paths.extend(backend.schema.iter().map(|path| suite.resolve(path)));
    paths
}

fn application() -> String {
    "app::testing::configure".into()
}

pub(super) fn run(suite: &Suite, only: &[String], threads: Option<usize>, cargo_args: &[String]) -> Result<bool> {
    let backend = suite.config.rust.as_ref().context("Add a [rust] section to run the tests against the application in Rust")?;
    let targets = suite.select(&backend.tests)?;
    let manifest = source::read_manifest(&suite.tests)?;
    let files: Vec<(&String, &serde_json::Value)> = manifest
        .iter()
        .filter(|(path, row)| source::selected(&targets, path) && row["cases"].as_array().is_some_and(|c| !c.is_empty()))
        .collect();
    ensure!(files.iter().any(|(path, _)| source::selected(only, path)), "No translated test of [rust] tests is selected");
    let krate = suite.resolve(&backend.krate).canonicalize().context("The [rust] crate does not exist")?;
    let home = suite.base.join(".laravel-test/rust");
    fs::create_dir_all(home.join("migrations"))?;
    fs::create_dir_all(home.join("tests"))?;
    // The suite's own build (see below) stays out of the application's repository.
    write_if_changed(&home.join(".gitignore"), b"/target\n")?;

    // The runtime, as each batch has it, and the backend that answers its steps.
    for name in ["runtime.rs", "testing.rs", "backend.rs"] {
        write_if_changed(&home.join(name), &fs::read(suite.asset(&format!("unit/{name}")))?)?;
    }
    let factories = suite.generated.path().join("factories.rs");
    let status = Command::new("php")
        .current_dir(&suite.root)
        .arg(suite.asset("runner/factories.php"))
        .arg(&suite.root)
        .arg(&factories)
        .status()?;
    ensure!(status.success(), "Cannot read the application's factories");
    write_if_changed(&home.join("factories.rs"), &fs::read(&factories)?)?;
    let mut signatures = signatures(&suite.root.join("tests"))?;
    signatures.push_str(&php_test_env(&suite.root));
    write_if_changed(&home.join("signatures.rs"), signatures.as_bytes())?;
    let schema = match &backend.schema {
        Some(path) => fs::read(suite.resolve(path))?,
        None => dump_schema(suite)?,
    };
    write_if_changed(&home.join("schema.sql"), &schema)?;
    write_if_changed(
        &home.join("migrations/2000_01_01_000000_load_schema.rs"),
        b"//! The tables of the PHP application's test database (schema.sql).\n\npub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {\n    tx.query(laravel::db::AssertSqlSafe(include_str!(\"../schema.sql\"))).unprepared().await?;\n\n    Ok(())\n}\n",
    )?;

    // laravel-rust rebuilds its test databases whenever the crate that calls `migrations!`
    // recompiles: in a library of their own, they outlive a new translation of the tests.
    write_if_changed(&home.join("src/lib.rs"), LIB.as_bytes())?;

    let (package, laravel) = app_package(&krate)?;
    let cargo = format!(
        "# Written by `cargo laravel-test suite rust`.\n[package]\nname = \"laravel-test-rust-backend\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = \"build.rs\"\n\n[dependencies]\napp = {{ package = {package:?}, path = {:?} }}\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false }}\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"net\", \"io-util\", \"time\"] }}\nregex = \"1\"\n\n[[test]]\nname = \"suite\"\npath = \"tests/suite.rs\"\nharness = true\n\n[profile.dev]\ndebug = \"line-tables-only\"\n\n# The dependencies, the application included, optimized: a case runs several times faster, and\n# only the tests, which change, build unoptimized.\n[profile.dev.package.\"*\"]\nopt-level = 3\n\n[workspace]\n",
        krate.display().to_string()
    );
    write_if_changed(&home.join("Cargo.toml"), cargo.as_bytes())?;
    write_if_changed(&home.join("build.rs"), BUILD.as_bytes())?;
    // The application's versions of the crates they share.
    if !home.join("Cargo.lock").is_file() && krate.join("Cargo.lock").is_file() {
        fs::copy(krate.join("Cargo.lock"), home.join("Cargo.lock"))?;
    }

    let mut rust = String::from(
        "// Written by `cargo laravel-test suite rust`: the translated tests, against the application in Rust.\n#![allow(dead_code, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens, unused_imports, unreachable_code, non_snake_case, clippy::all)]\ninclude!(\"../runtime.rs\");\ninclude!(\"../testing.rs\");\ninclude!(\"../backend.rs\");\ninclude!(\"../factories.rs\");\ninclude!(\"../signatures.rs\");\n",
    );
    // The helpers file may also have `configure`, which sets a key of config([...]).
    let mut configure = "None";
    match &backend.helpers {
        Some(path) => {
            let path = suite.resolve(path).canonicalize().context("The [rust] helpers file does not exist")?;
            if fs::read_to_string(&path)?.contains("pub fn configure(") {
                configure = "Some(helpers::configure)";
            }
            writeln!(rust, "#[path = {:?}]\nmod helpers;", path.display().to_string())?;
        }
        None => rust.push_str("mod helpers {\n    pub fn helpers() -> Vec<(&'static str, super::rust_backend::Helper)> {\n        Vec::new()\n    }\n}\n"),
    }
    let enums = suite.tests.join(source::ENUMS);
    let enums = if enums.is_file() { fs::read_to_string(enums)? } else { String::new() };
    writeln!(rust, "mod enums {{\nuse super::*;\n{enums}\n}}")?;
    writeln!(rust, "use laravel_test_rust_backend::schema;\n")?;
    let mut env = backend.env.clone();
    if !env.contains_key("DATABASE_URL") {
        // A database of its own beside the PHP one, on the same server.
        let php = php_env(suite);
        let get = |key: &str, default: &str| php.get(key).filter(|v| !v.is_empty()).cloned().unwrap_or_else(|| default.to_string());
        let password = php.get("DB_PASSWORD").filter(|v| !v.is_empty()).map(|p| format!(":{p}")).unwrap_or_default();
        env.insert(
            "DATABASE_URL".into(),
            format!("postgres://{}{password}@{}:{}/{}_rust", get("DB_USERNAME", "postgres"), get("DB_HOST", "127.0.0.1"), get("DB_PORT", "5432"), suite.config.database),
        );
    }
    let mut envs = String::new();
    for (name, value) in &env {
        write!(envs, "({name:?}, {value:?}), ")?;
    }
    writeln!(
        rust,
        "pub fn application(overrides: &[(String, Value)]) -> laravel::Application {{\n    let overrides = overrides.to_vec();\n    {}()\n        .with_migrations(schema())\n        .with_envs(rust_backend::relayed(&[{envs}]))\n        .with_config(move |config, _| rust_backend::configure(config, &overrides, {configure}))\n        .create()\n}}\n",
        backend.application
    )?;
    // Every file of [rust] tests is in the crate, and the files asked for (by path or by TIA) are
    // chosen when it runs: another choice of files does not build the tests again.
    let mut cases = 0;
    let mut chosen = Vec::new();
    let mut functions = std::collections::BTreeSet::new();
    for (index, (path, row)) in files.iter().enumerate() {
        let file = source::rust_path(&suite.tests, path)?;
        let code = fs::read_to_string(&file).with_context(|| format!("Cannot read {}: translate the suite again", file.display()))?;
        functions.extend(source::php_functions(&suite.tests, &code)?);
        let code = source::raising(&code).with_context(|| format!("Cannot read the Rust of {}", file.display()))?;
        writeln!(rust, "// {path}\n#[rustfmt::skip]\nmod f{index} {{\nuse super::*;\nconst PHP_FILE: usize = {index};\n{code}\n}}")?;
        let stem = Path::new(path.as_str()).file_stem().and_then(|s| s.to_str()).unwrap_or("test");
        for case in row["cases"].as_array().into_iter().flatten() {
            let (Some(function), Some(name)) = (case[0].as_str(), case[1].as_str()) else { bail!("Invalid case in {path}") };
            let call = if code.contains(&format!("pub async fn {function}(")) { format!("|| run(f{index}::{function}())") } else { format!("f{index}::{function}") };
            writeln!(rust, "// {name}\n#[test]\nfn {stem}__{function}() {{\n    rust_backend::run({name:?}, application, {call});\n}}")?;
            cases += 1;
            let test = format!("{stem}__{function}");
            if source::selected(only, path) && (backend.cases.is_empty() || backend.cases.iter().any(|case| test.contains(case.as_str()))) {
                chosen.push(test);
            }
        }
    }
    // The PHP functions of the files, which the evaluator runs when it reads all they do.
    rust.push_str("pub static PHP_FUNCTIONS: &[&str] = &[\n");
    for function in &functions {
        let mut marks = "#".to_string();
        while function.contains(&format!("\"{marks}")) {
            marks.push('#');
        }
        writeln!(rust, "    r{marks}\"{function}\"{marks},")?;
    }
    rust.push_str("];\n");
    write_if_changed(&home.join("tests/suite.rs"), rust.as_bytes())?;
    let asked = files.iter().filter(|(path, _)| source::selected(only, path)).count();
    println!("Rust backend: {} of {cases} cases, of {asked} of {} files, against {}", chosen.len(), files.len(), krate.display());
    if chosen.is_empty() {
        println!("No case of these files is in [rust] cases; nothing to run");
        return Ok(true);
    }

    // As the batches of the PHP path: Forge where it is, else LLVM. Forge builds the crate cold in
    // about half the time and a third of the CPU, and what it makes runs as fast.
    let rustc = crate::codegen::Rustc::select(&suite.config.codegen)?;
    println!("Compiling with {}.", rustc.name());
    // Its own build: the application's own target builds the dependencies unoptimized. Each
    // compiler keeps its own, so that falling back to LLVM rebuilds nothing of Forge's.
    let target = if rustc.name() == "Forge" { home.join("target/forge") } else { home.join("target") };
    let mut command = Command::new("cargo");
    command
        .current_dir(&home)
        .args(["test", "--test", "suite", "--"])
        // --workers, as for the PHP path: --workers 1 runs the cases one after another.
        .arg(format!("--test-threads={}", threads.unwrap_or(suite.config.workers.min(workers())).max(1)))
        .args(cargo_args);
    // All of them: by the filters of [rust] cases; some files: by the names of their cases.
    if only.is_empty() {
        command.args(&backend.cases);
    } else {
        command.arg("--exact").args(&chosen);
    }
    command
        .env("CARGO_TARGET_DIR", target);
    rustc.cargo(&mut command);
    // The PHP of a step is evaluated recursively, in a debug build: more than the 2 MiB of a test's thread.
    if std::env::var_os("RUST_MIN_STACK").is_none() {
        command.env("RUST_MIN_STACK", (16 << 20).to_string());
    }
    Ok(command.status().context("Cannot start cargo")?.success())
}

/// The parameters of the PHP functions and methods under the application's tests, for the named
/// arguments of a step: `("makeUser", &[("role", ""), ("projects", "[]")])`, each with its
/// default ("" when it has none). A method is `Class::method`.
fn signatures(tests: &Path) -> Result<String> {
    let mut files = Vec::new();
    let mut pending = vec![tests.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "php") {
                files.push(path);
            }
        }
    }
    files.sort();
    let mut seen = std::collections::BTreeSet::new();
    let mut out = String::from("// Written by `cargo laravel-test suite rust`: the PHP signatures of the tests' functions.\npub mod signatures {\n    pub static SIGNATURES: &[(&str, &[(&str, &str)])] = &[\n");
    for file in files {
        let code = fs::read_to_string(&file).unwrap_or_default();
        for (name, params) in php_functions(&code) {
            if !seen.insert(name.clone()) {
                continue;
            }
            let params: Vec<String> = params.iter().map(|(param, default)| format!("({param:?}, {default:?})")).collect();
            writeln!(out, "        ({name:?}, &[{}]),", params.join(", "))?;
        }
    }
    out.push_str("    ];\n}\n");
    Ok(out)
}

/// The `APP_KEY` and `APP_CIPHER` the PHP tests run with, for the casts the evaluator encrypts as
/// Laravel does: phpunit.xml's `<env>` or `<server>` first, as PHPUnit sets them, then
/// `.env.testing`. The application's `.env` is not read: its key is not the tests'.
fn php_test_env(root: &Path) -> String {
    let mut found = |name: &str| -> Option<String> {
        for file in ["phpunit.xml", "phpunit.xml.dist"] {
            let Ok(xml) = fs::read_to_string(root.join(file)) else { continue };
            for tag in xml.split('<').filter(|tag| tag.starts_with("env ") || tag.starts_with("server ")) {
                let attribute = |key: &str| tag.split(&format!("{key}=\"")).nth(1).and_then(|rest| rest.split('"').next());
                if attribute("name") == Some(name) {
                    return attribute("value").map(str::to_owned);
                }
            }
            break;
        }
        let env = fs::read_to_string(root.join(".env.testing")).ok()?;
        env.lines().find_map(|line| {
            let value = line.trim().strip_prefix(name)?.strip_prefix('=')?;
            Some(value.trim().trim_matches('"').trim_matches('\'').to_owned())
        })
    };
    let key = found("APP_KEY").filter(|key| !key.is_empty());
    let cipher = found("APP_CIPHER").filter(|cipher| !cipher.is_empty());
    format!(
        "\n// The APP_KEY and APP_CIPHER of the PHP tests.\npub mod php_env {{\n    pub static APP_KEY: Option<&str> = {key:?};\n    pub static APP_CIPHER: Option<&str> = {cipher:?};\n}}\n"
    )
}

/// The functions of PHP code with their parameters: `name` or `Class::name`.
fn php_functions(code: &str) -> Vec<(String, Vec<(String, String)>)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut class: Option<String> = None;
    let mut at = 0;
    let word_at = |at: usize, word: &str| {
        bytes[at..].starts_with(word.as_bytes())
            && (at == 0 || !(bytes[at - 1].is_ascii_alphanumeric() || bytes[at - 1] == b'_' || bytes[at - 1] == b'$'))
            && bytes.get(at + word.len()).is_some_and(|b| b.is_ascii_whitespace())
    };
    let name_after = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let start = at;
        while bytes.get(at).is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_') {
            at += 1;
        }
        (code[start..at].to_owned(), at)
    };
    while at < bytes.len() {
        if word_at(at, "class") || word_at(at, "trait") {
            let (name, end) = name_after(at + 5);
            if !name.is_empty() {
                class = Some(name);
            }
            at = end.max(at + 1);
            continue;
        }
        if word_at(at, "function") {
            let (name, mut end) = name_after(at + 8);
            while bytes.get(end).is_some_and(u8::is_ascii_whitespace) {
                end += 1;
            }
            if name.is_empty() || bytes.get(end) != Some(&b'(') {
                at += 8;
                continue;
            }
            // The parameters, up to the parenthesis that closes them.
            let mut depth = 0;
            let mut close = end;
            for (offset, byte) in bytes[end..].iter().enumerate() {
                match byte {
                    b'(' | b'[' => depth += 1,
                    b')' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            close = end + offset;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            let mut params = Vec::new();
            let (mut part, mut level) = (String::new(), 0);
            for c in code[end + 1..close].chars().chain([',']) {
                match c {
                    '(' | '[' => level += 1,
                    ')' | ']' => level -= 1,
                    ',' if level == 0 => {
                        let text = std::mem::take(&mut part);
                        let (head, default) = match text.split_once('=') {
                            Some((head, default)) => (head.to_owned(), default.trim().to_owned()),
                            None => (text.clone(), String::new()),
                        };
                        if let Some(dollar) = head.find('$') {
                            let param: String = head[dollar + 1..].chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
                            if !param.is_empty() {
                                params.push((param, default));
                            }
                        }
                        continue;
                    }
                    _ => {}
                }
                part.push(c);
            }
            let line_start = code[..at].rfind('\n').map_or(0, |n| n + 1);
            let indented = at > line_start && code[line_start..at].trim().chars().all(|c| c.is_ascii_lowercase() || c.is_whitespace());
            let qualified = match (&class, indented && at > line_start) {
                (Some(class), true) => format!("{class}::{name}"),
                _ => name,
            };
            out.push((qualified, params));
            at = close.max(at + 1);
            continue;
        }
        at += 1;
    }
    out
}

fn write_if_changed(path: &Path, content: &[u8]) -> Result<()> {
    if fs::read(path).ok().as_deref() != Some(content) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    Ok(())
}

// The application crate's package name and its laravel-rust requirement.
fn app_package(krate: &Path) -> Result<(String, String)> {
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(krate.join("Cargo.toml"))?)?;
    let package = manifest["package"]["name"].as_str().context("The [rust] crate has no package name")?.to_string();
    let laravel = manifest
        .get("dependencies")
        .and_then(|deps| deps.as_table())
        .and_then(|deps| deps.iter().find(|(name, spec)| *name == "laravel-rust" || spec.get("package").and_then(|p| p.as_str()) == Some("laravel-rust")))
        .map(|(_, spec)| spec.clone())
        .context("The [rust] crate does not depend on laravel-rust")?;
    let requirement = match &laravel {
        toml::Value::String(version) => format!("version = {version:?}"),
        spec => match (spec.get("version"), spec.get("path"), spec.get("git")) {
            (_, Some(path), _) => format!("path = {:?}", krate.join(path.as_str().unwrap_or_default()).display().to_string()),
            (_, _, Some(git)) => format!("git = {git}"),
            (Some(version), _, _) => format!("version = {version}"),
            _ => bail!("Cannot read the laravel-rust requirement of the [rust] crate"),
        },
    };
    Ok((package, requirement))
}

// The tables of the PHP test database, without what pg_dump adds for psql or for the owner.
fn dump_schema(suite: &Suite) -> Result<Vec<u8>> {
    let env = php_env(suite);
    let mut command = Command::new("pg_dump");
    command.args(["--schema-only", "--no-owner", "--no-privileges", "--no-comments"]).arg(&suite.config.database);
    for (key, var) in [("DB_HOST", "PGHOST"), ("DB_PORT", "PGPORT"), ("DB_USERNAME", "PGUSER"), ("DB_PASSWORD", "PGPASSWORD")] {
        if let Some(value) = env.get(key) {
            command.env(var, value);
        }
    }
    let output = command.output().context("Cannot start pg_dump")?;
    ensure!(output.status.success(), "pg_dump of {} failed: {}", suite.config.database, String::from_utf8_lossy(&output.stderr).trim());
    let mut sql = String::new();
    for line in String::from_utf8(output.stdout)?.lines() {
        let skip = line.starts_with("--") || line.starts_with('\\') || line.starts_with("SET ") || line.starts_with("SELECT pg_catalog.set_config") || line.is_empty();
        if !skip {
            sql.push_str(line);
            sql.push('\n');
        }
    }
    Ok(sql.into_bytes())
}

// The database connection of the PHP tests: the application's .env, its .env.testing, the
// <env> of phpunit.xml, the suite's [env] and this process's environment, each over the one before.
fn php_env(suite: &Suite) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for name in [".env", ".env.testing"] {
        let Ok(text) = fs::read_to_string(suite.root.join(name)) else { continue };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = key.trim().trim_start_matches("export ").to_string();
            if key.starts_with('#') {
                continue;
            }
            env.insert(key, value.trim().trim_matches('"').trim_matches('\'').to_string());
        }
    }
    if let Ok(xml) = fs::read_to_string(suite.root.join("phpunit.xml")) {
        for tag in xml.split("<env ").skip(1) {
            let attribute = |name: &str| tag.split_once(&format!("{name}=\"")).and_then(|(_, rest)| rest.split_once('"')).map(|(value, _)| value.to_string());
            if let (Some(name), Some(value)) = (attribute("name"), attribute("value")) {
                env.insert(name, value);
            }
        }
    }
    env.extend(suite.config.env.clone());
    for key in ["DB_HOST", "DB_PORT", "DB_USERNAME", "DB_PASSWORD"] {
        if let Ok(value) = std::env::var(key) {
            env.insert(key.to_string(), value);
        }
    }
    env
}
