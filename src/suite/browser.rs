//! `suite browser php|rust|compare`: the browser tests of `[browser] tests`, whole in Rust, against the
//! application in PHP and against the one in Rust.
//!
//! The translated file is one, and nothing in it says where it runs. This writes two crates in
//! `.laravel-test/browser/` that compile it: `php`, over the generated models in
//! `.laravel-test/application/`, and `rust`, over the application's own.
use super::{Suite, rust, workers};
use crate::source;
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

#[path = "../../migration/unit/inputs.rs"]
mod inputs;

#[derive(Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Browser {
    /// The browser test files and folders. Default: `tests/Browser`.
    #[serde(default = "tests")]
    pub(super) tests: Vec<String>,
    /// The application's crate, relative to the configuration. Its library is `app`. Default: that of `[rust]`.
    #[serde(rename = "crate")]
    krate: Option<PathBuf>,
    /// The function that returns its test application's builder. Default: that of `[rust]`.
    application: Option<String>,
    /// Rust versions of the PHP functions of the tests, as in `[rust]`.
    helpers: Option<PathBuf>,
    /// How many cases run at once. Default: `workers`.
    workers: Option<usize>,
    /// A PostgreSQL database that the project prepared: each case has a copy of it. Default: a new one, with the
    /// migrations and the seeders of `[template]`.
    database: Option<String>,
    /// PHP that runs once the application has booted, when its models are read: what starts a tenant.
    boot: Option<PathBuf>,
    /// The environment of the application in Rust.
    #[serde(default)]
    env: BTreeMap<String, String>,
}

fn tests() -> Vec<String> {
    vec!["tests/Browser".into()]
}

/// The files of migration/unit that the evaluator (backend.rs) has as modules, in every crate.
const EVALUATOR: &[&str] = &[
    "laravel_data.rs",
    "doubles.rs",
    "doubled_disks.rs",
    "models.rs",
    "steps.rs",
    "jobs.rs",
    "facades.rs",
    "forms.rs",
    "logs.rs",
    "environment.rs",
    "media.rs",
    "mailer.rs",
    "disks.rs",
    "connections.rs",
    "bindings.rs",
    "relay.rs",
    "wire.rs",
    "checkout.rs",
    "fixtures.rs",
    "spreadsheets.rs",
    "word.rs",
    "xml.rs",
    "openssl.rs",
    "processes.rs",
    "events.rs",
    "tenancy.rs",
    "packages.rs",
    "translations.rs",
    "seeders.rs",
    "shared.rs",
    "answers.rs",
];

/// What the crates that this file writes take of migration/unit besides.
const RUNTIME: [&str; 4] = ["runtime.rs", "testing.rs", "backend.rs", "language.rs"];

const BUILD: &str = r#"fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    for name in ["rust_backend", "rust_data", "php_application", "direct_engine", "relay_crate", "rust_events", "unit_runtime"] {
        println!("cargo::rustc-check-cfg=cfg({name})");
    }
    println!("cargo::rustc-cfg=rust_backend");
    println!("cargo::rustc-cfg=rust_data");
    if std::env::var_os("CARGO_FEATURE_PHP").is_some() {
        println!("cargo::rustc-cfg=php_application");
    }
    if std::env::var_os("CARGO_FEATURE_EVENTS").is_some() {
        println!("cargo::rustc-cfg=rust_events");
    }
    if std::env::var_os("CARGO_FEATURE_DIRECT").is_some() {
        println!("cargo::rustc-cfg=direct_engine");
    }
}
"#;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Side {
    Php,
    Rust,
}

/// What the application in Rust uses next to the one in PHP, whose drivers have names of their own.
pub(super) const OWN_STORES: [(&str, &str); 6] = [
    ("BROADCAST_CONNECTION", "discard"),
    ("CACHE_STORE", "memory"),
    ("FILESYSTEM_DISK", "local"),
    ("MAIL_MAILER", "log"),
    ("QUEUE_CONNECTION", "sync"),
    ("SESSION_DRIVER", "memory"),
];

impl Side {
    fn name(self) -> &'static str {
        match self {
            Self::Php => "php",
            Self::Rust => "rust",
        }
    }
    fn application(self) -> &'static str {
        match self {
            Self::Php => "the application in PHP",
            Self::Rust => "the application in Rust",
        }
    }
}

/// A case of the manifest.
#[derive(Clone)]
struct Case {
    file: String,
    name: String,
    /// `f0__pest_1_lists`, its test in both crates. None when it isn't in them.
    test: Option<String>,
    /// Why the comparison can't have it.
    reason: Option<String>,
    kind: Kind,
    engine: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Whole in Rust, its data included.
    Rust,
    /// Some step of its data needs PHP.
    Php,
    /// The translator leaves it for a person.
    Review,
    /// Pest skips it always.
    Inactive,
}

#[derive(Clone, Debug, PartialEq)]
struct Outcome {
    status: String,
    message: String,
    seconds: f64,
}

struct RunFiles {
    log: PathBuf,
    results: PathBuf,
}

impl RunFiles {
    fn new(home: &Path, side: Side) -> Self {
        Self {
            log: home.join(format!("run-{}.log", side.name())),
            results: home.join(format!("results-{}.jsonl", side.name())),
        }
    }

    fn json(&self) -> Value {
        json!({"log": self.log.to_string_lossy(), "results": self.results.to_string_lossy()})
    }
}

pub(super) fn run(
    suite: &Suite,
    given: &[String],
    case_name: Option<&str>,
    threads: Option<usize>,
    report: Option<PathBuf>,
) -> Result<bool> {
    let (mode, only) = given.split_first().context(
        "Say against which application: suite browser php|rust|compare [TEST_FILE_OR_FOLDER]...",
    )?;
    let sides: &[Side] = match mode.as_str() {
        "php" => &[Side::Php],
        "rust" => &[Side::Rust],
        "compare" => &[Side::Php, Side::Rust],
        other => bail!("suite browser {other}: expected php, rust or compare"),
    };
    let browser = suite
        .config
        .browser
        .as_ref()
        .context("Add a [browser] section to run the browser tests with their data in Rust")?;
    let home = suite.base.join(".laravel-test/browser");
    let _lock = rust::lock(suite, "browser")?;
    let project = Project::new(suite, browser.clone(), home.clone(), false, None, false)?;
    project.models(true)?;
    let compiled = project.translate(&suite.select(&browser.tests)?, &suite.select(only)?)?;
    let cases = select_case(&compiled, case_name)?;
    summary(cases);
    let files = project.translated(&compiled)?;
    let chosen: Vec<&Case> = cases
        .iter()
        .filter(|case| case.kind == Kind::Rust)
        .collect();
    ensure!(!cases.is_empty(), "No browser test is selected");
    let threads = threads
        .or(browser.workers)
        .unwrap_or(suite.config.workers.min(workers()))
        .max(1);
    // Carry the record for this build into both runs without making Cargo depend on its contents.
    let inputs = tempfile::NamedTempFile::new_in(&home)?;
    fs::copy(project.generated.join("inputs.txt"), inputs.path())?;
    // Both are built before any runs: a build takes the processor that the times would need.
    for &side in sides {
        // Keep the compiled suite for the selected files reusable when only the case name changes.
        project.write_crate(side, &compiled)?;
        if !chosen.is_empty() {
            project.build(side)?;
        }
    }
    let mut outcomes = BTreeMap::new();
    let mut runs = BTreeMap::new();
    for &side in sides {
        let started = Instant::now();
        let found = if chosen.is_empty() {
            BTreeMap::new()
        } else {
            let files = RunFiles::new(&home, side);
            let found = project.execute(side, &chosen, threads, &files, inputs.path())?;
            runs.insert(side.name(), files.json());
            found
        };
        let count = |status: &str| found.values().filter(|one| one.status == status).count();
        println!(
            "Against {}: {} passed, {} failed, {} can't run there, {} skipped, {} without a result, in {:.1} s with {threads} at once",
            side.application(),
            count("passed"),
            count("failed"),
            count("needs_php"),
            count("skipped"),
            chosen.len() - found.len(),
            started.elapsed().as_secs_f64(),
        );
        outcomes.insert(side.name(), found);
    }
    let rows: Vec<Row> = cases
        .iter()
        .map(|case| Row::of(case, sides, &outcomes))
        .collect();
    if sides.len() == 2 {
        table(&rows);
    } else {
        for row in rows.iter().filter(|row| !row.message.is_empty()) {
            println!(
                "  {}: {}\n    {}",
                row.verdict,
                row.name,
                first_lines(&row.message)
            );
        }
    }
    let mut totals = BTreeMap::new();
    for row in &rows {
        *totals.entry(row.verdict).or_insert(0usize) += 1;
    }
    if let Some(path) = report {
        let list: Vec<Value> = rows.iter().map(Row::json).collect();
        super::write_report(
            &path,
            &json!({"mode": mode, "engine": engine()?, "workers": threads, "totals": totals, "files": files, "cases": list, "runs": runs}),
        )
        .with_context(|| format!("Cannot write {}", path.display()))?;
    }
    if sides.len() == 2 {
        let line: Vec<String> = totals
            .iter()
            .map(|(verdict, count)| format!("{count} {verdict}"))
            .collect();
        println!("{} cases: {}", rows.len(), line.join(", "));
    }
    ensure!(
        project.translated(&compiled)? == files,
        "A translated file changed while it ran: the results are not of one test"
    );
    // Only a case that passed everywhere it had to is a pass; what can't be compared was said, and isn't one.
    let passed = rows
        .iter()
        .any(|row| matches!(row.verdict, PASSES | "passes"));
    Ok(passed
        && rows.iter().all(|row| {
            matches!(
                row.verdict,
                PASSES | "passes" | CANNOT | "needs PHP" | "skipped by the test"
            )
        }))
}

/// `rust_data`: the process that makes the rows of the factories in Rust, compiled for the application as it
/// is now. It only reads the application, so a run with nothing new asks cargo and goes on.
pub(super) fn data(suite: &Suite) -> Result<(PathBuf, fs::File, fs::File)> {
    let home = suite.base.join(".laravel-test/data");
    // Only one build can rewrite and start the data executable. Existing processes
    // use their already opened executable and hold a shared application lock.
    let build_lock = rust::lock(suite, "data")?;
    let browser = suite.config.browser.clone().unwrap_or_default();
    let project = Project::new(suite, browser, home.clone(), true, None, true)?;
    ensure!(
        project.driver == "pgsql",
        "needs PHP (rust_data supports PostgreSQL and SQLite, and DB_CONNECTION is {})",
        project.driver
    );
    let build = || -> Result<()> {
        project.write_data()?;
        let status = Command::new("cargo")
            .current_dir(home.join("process"))
            .args(["build", "--quiet"])
            .env("CARGO_TARGET_DIR", home.join("target"))
            .status()
            .context("Cannot start cargo")?;
        ensure!(
            status.success(),
            "The models of the application in Rust do not compile: see the errors above"
        );
        Ok(())
    };
    if project.models(false)? {
        build()?;
    } else {
        project.application_lock.unlock()?;
        project.application_lock.lock()?;
        project.models(true)?;
        build()?;
        let before = project.stamps()?;
        project.application_lock.unlock()?;
        project.application_lock.lock_shared()?;
        ensure!(
            project.stamps()? == before && project.models(false)?,
            "The application changed while starting the Rust data process: run the command again"
        );
    }
    Ok((
        home.join("target/debug/laravel-test-data"),
        project.application_lock,
        build_lock,
    ))
}

const PASSES: &str = "passes on both";
const FAILS: &str = "fails on both";
const ONLY_PHP: &str = "only PHP passes";
const ONLY_RUST: &str = "only Rust passes";
const CANNOT: &str = "can't be compared";
const LOST: &str = "didn't run";

struct Row<'a> {
    file: &'a str,
    name: &'a str,
    engine: &'a str,
    verdict: &'static str,
    message: String,
    php: Option<Outcome>,
    rust: Option<Outcome>,
}

impl<'a> Row<'a> {
    fn of(
        case: &'a Case,
        sides: &[Side],
        outcomes: &BTreeMap<&str, BTreeMap<String, Outcome>>,
    ) -> Self {
        let on = |side: Side| {
            let test = case.test.as_ref()?;
            outcomes.get(side.name())?.get(test).cloned()
        };
        let (php, rust) = (on(Side::Php), on(Side::Rust));
        let (verdict, message) = if let Some(reason) = &case.reason {
            (
                if sides.len() == 2 {
                    CANNOT
                } else {
                    "needs PHP"
                },
                reason.clone(),
            )
        } else if sides.len() == 2 {
            compared(php.as_ref(), rust.as_ref())
        } else {
            let one = if sides[0] == Side::Php { &php } else { &rust };
            match one {
                None => (LOST, "no result".to_owned()),
                Some(one) => match one.status.as_str() {
                    "passed" => ("passes", String::new()),
                    "skipped" => ("skipped by the test", one.message.clone()),
                    "needs_php" => ("needs PHP", one.message.clone()),
                    "not_run" => (LOST, one.message.clone()),
                    _ => ("fails", one.message.clone()),
                },
            }
        };
        Self {
            file: &case.file,
            name: &case.name,
            engine: &case.engine,
            verdict,
            message,
            php,
            rust,
        }
    }

    fn json(&self) -> Value {
        let side = |outcome: &Option<Outcome>| {
            outcome.as_ref().map(
                |one| json!({"status": one.status, "message": one.message, "seconds": one.seconds}),
            )
        };
        json!({"file": self.file, "case": self.name, "engine": self.engine, "verdict": self.verdict, "reason": self.message, "php": side(&self.php), "rust": side(&self.rust)})
    }
}

/// What two results of a case say. One that is missing or skipped is never a pass.
fn compared(php: Option<&Outcome>, rust: Option<&Outcome>) -> (&'static str, String) {
    let (Some(php), Some(rust)) = (php, rust) else {
        let lost = match (php, rust) {
            (None, None) => "no result on either",
            (None, _) => "no result against the application in PHP",
            _ => "no result against the application in Rust",
        };
        return (LOST, lost.to_owned());
    };
    for (verdict, statuses) in [
        (LOST, &["not_run"][..]),
        (CANNOT, &["needs_php", "skipped"]),
    ] {
        let said: Vec<String> = [(php, Side::Php), (rust, Side::Rust)]
            .iter()
            .filter(|(one, _)| statuses.contains(&one.status.as_str()))
            .map(|(one, side)| format!("against {}: {}", side.application(), one.message))
            .collect();
        if !said.is_empty() {
            return (verdict, said.join("; "));
        }
    }
    match (php.status.as_str(), rust.status.as_str()) {
        ("passed", "passed") => (PASSES, String::new()),
        ("passed", _) => (ONLY_PHP, rust.message.clone()),
        (_, "passed") => (ONLY_RUST, php.message.clone()),
        _ => (
            FAILS,
            format!(
                "PHP: {}\nRust: {}",
                first_lines(&php.message),
                first_lines(&rust.message)
            ),
        ),
    }
}

fn first_lines(message: &str) -> String {
    let lines: Vec<&str> = message
        .lines()
        .filter(|line| !line.trim().is_empty())
        .take(3)
        .collect();
    let text = lines.join(" / ");
    if text.chars().count() > 300 {
        format!("{}...", text.chars().take(297).collect::<String>())
    } else {
        text
    }
}

fn table(rows: &[Row]) {
    let seconds = |one: &Option<Outcome>| {
        one.as_ref()
            .map_or("-".to_owned(), |one| format!("{:.2} s", one.seconds))
    };
    let mut file = "";
    for row in rows {
        if row.file != file {
            file = row.file;
            println!("{file}");
        }
        println!(
            "  {:<18} PHP {:>8}  Rust {:>8}  {}",
            row.verdict,
            seconds(&row.php),
            seconds(&row.rust),
            row.name
        );
        if !row.message.is_empty() {
            println!("  {:<18} {}", "", first_lines(&row.message));
        }
    }
}

fn select_case<'a>(cases: &'a [Case], name: Option<&str>) -> Result<&'a [Case]> {
    let Some(name) = name else {
        return Ok(cases);
    };
    let mut matching = cases
        .iter()
        .enumerate()
        .filter(|(_, case)| case.name == name);
    let (index, first) = matching
        .next()
        .with_context(|| format!("No browser case named {name:?} in the selected files"))?;
    if let Some((_, other)) = matching.next() {
        bail!(
            "Browser case {name:?} is ambiguous in {} and {}",
            first.file,
            other.file
        );
    }
    Ok(&cases[index..=index])
}

fn summary(cases: &[Case]) {
    let count = |kind: Kind| cases.iter().filter(|case| case.kind == kind).count();
    println!(
        "{} browser cases: {} whole in Rust, data included; {} need PHP for their data; {} in review; {} that Pest skips",
        cases.len(),
        count(Kind::Rust),
        count(Kind::Php),
        count(Kind::Review),
        count(Kind::Inactive)
    );
    let mut reasons: BTreeMap<&str, usize> = BTreeMap::new();
    for case in cases
        .iter()
        .filter(|case| case.kind == Kind::Php || case.kind == Kind::Review)
    {
        *reasons
            .entry(case.reason.as_deref().unwrap_or_default())
            .or_default() += 1;
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
    for (reason, count) in reasons {
        println!("  {count}: {}", first_lines(reason));
    }
}

fn engine() -> Result<&'static str> {
    Ok(
        match std::env::var("LARAVEL_TEST_BROWSER_ENGINE").as_deref() {
            Err(_) | Ok("" | "playwright") => "playwright",
            Ok("direct") => "direct",
            Ok(other) => {
                bail!("LARAVEL_TEST_BROWSER_ENGINE={other}: expected direct or playwright")
            }
        },
    )
}

#[derive(Deserialize, Serialize, PartialEq, Eq)]
struct TemplateLocation {
    name: String,
    host: String,
    port: String,
}

pub(super) struct Project<'a> {
    suite: &'a Suite,
    browser: Browser,
    /// The generated test crate and the evidence of this mode's runs.
    home: PathBuf,
    /// The common template and factory output for these PHP settings.
    application: PathBuf,
    old_application: PathBuf,
    /// The models and the facts that depend on which tests and events they support.
    generated: PathBuf,
    other_variant: PathBuf,
    model_tests: Vec<String>,
    /// The seeders are read by path at run time, so the lock lasts through the cases.
    application_lock: fs::File,
    /// The environment of the application in PHP.
    env: BTreeMap<String, String>,
    driver: String,
    template: String,
    /// The events of the models run in PHP (`rust_data`), and not in Rust.
    remote: bool,
    /// The tables of `[rust] schema`, for an application whose migrations don't run.
    schema: Option<PathBuf>,
    /// The tables are those of the suite's database, which must have them: `suite rust` without `[rust] schema`.
    suite_tables: bool,
}

impl<'a> Project<'a> {
    fn new(
        suite: &'a Suite,
        browser: Browser,
        home: PathBuf,
        remote: bool,
        schema: Option<PathBuf>,
        shared: bool,
    ) -> Result<Self> {
        let env = rust::php_env(suite);
        let driver = env
            .get("DB_CONNECTION")
            .cloned()
            .unwrap_or_else(|| "sqlite".into());
        ensure!(
            ["sqlite", "pgsql", "mysql", "mariadb"].contains(&driver.as_str()),
            "suite browser supports SQLite, PostgreSQL, MySQL and MariaDB, and DB_CONNECTION is {driver}"
        );
        let relative = |path: &Path| path.strip_prefix(&suite.base).unwrap_or(path).to_owned();
        // migrate() gives [browser] database precedence over [rust] schema.
        let schema = schema.filter(|_| browser.database.is_none());
        let root = relative(&suite.root);
        let schema_path = schema.as_deref().map(relative);
        let boot = browser
            .boot
            .as_ref()
            .map(|boot| relative(&suite.resolve(boot)));
        let template = suite
            .config
            .template
            .as_ref()
            .map(|template| (&template.seeder, template.seed));
        let data = suite.config.rust.as_ref().map(|backend| &backend.data);
        let key = super::digest_text(&format!(
            "{:?}",
            (
                &root,
                &suite.config.database,
                &driver,
                &browser.database,
                &schema_path,
                &boot,
                template,
                data
            )
        ));
        let old_key = super::digest_text(&format!(
            "{:?}",
            (
                &root,
                &suite.config.database,
                &env,
                &browser.database,
                &schema_path,
                &boot,
                template,
                data
            )
        ));
        let cache = suite.base.join(".laravel-test/application");
        let application = cache.join(&key);
        let old_application = cache.join(old_key);
        let template = if driver == "sqlite" {
            application.join("template.sqlite").display().to_string()
        } else {
            // Different checkouts on the same server also have distinct templates.
            format!(
                "lt_app_{}",
                super::digest_text(&format!("{:?} {key}", suite.base))
            )
        };
        let mut native = browser.tests.clone();
        if let Some(backend) = &suite.config.rust {
            // An empty list tells models.php to read every model.
            if suite.config.browser.is_none() {
                native.clone_from(&backend.tests);
            } else if native.is_empty() || backend.tests.is_empty() {
                native.clear();
            } else {
                native.extend_from_slice(&backend.tests);
            }
        }
        native.sort();
        native.dedup();
        let php = application.join(format!(
            "php-{}",
            super::digest_text(&format!("{:?}", browser.tests))
        ));
        let rust = application.join(format!(
            "rust-{}",
            super::digest_text(&format!("{native:?}"))
        ));
        let (generated, other_variant, model_tests) = if remote {
            (php, rust, browser.tests.clone())
        } else {
            (rust, php, native)
        };
        let application_lock = rust::lock_mode(suite, "application", shared)?;
        Ok(Self {
            suite,
            browser,
            home,
            application,
            old_application,
            generated,
            other_variant,
            model_tests,
            application_lock,
            env,
            driver,
            template,
            remote,
            schema,
            suite_tables: false,
        })
    }

    /// The models of the application for the cases of `suite rust`, in the crate that it writes in `home`.
    pub(super) fn of_rust(suite: &'a Suite, backend: &rust::Backend, home: &Path) -> Result<Self> {
        let mut browser = suite.config.browser.clone().unwrap_or_default();
        browser.krate = Some(backend.krate.clone());
        if browser.database.is_none()
            && backend.schema.is_none()
            && rust::php_env(suite)
                .get("DB_CONNECTION")
                .is_some_and(|driver| driver == "pgsql")
            && rust::begins_with_rows(&suite.root)
        {
            browser.database = Some(suite.config.database.clone());
        }
        let schema = backend.schema.as_ref().map(|path| suite.resolve(path));
        let suite_tables = schema.is_none();
        let mut project = Self::new(suite, browser, home.to_owned(), false, schema, false)?;
        project.suite_tables = suite_tables;
        project.models(true)?;
        Ok(project)
    }

    /// What the evaluator knows of the application, beside the tests of `suite rust`, and the names of its models.
    pub(super) fn write_facts(&self, home: &Path) -> Result<String> {
        self.write_unit(home, &["cases.rs"])?;
        write_if_changed(&home.join("typed.rs"), self.typed(Side::Rust)?.as_bytes())?;
        let typed = fs::read_to_string(self.fact("typed.rs"))?;
        Ok(located(&typed, &app_models(&self.krate()?)?).1)
    }

    fn keeps_models(&self) -> bool {
        self.remote
            || self.suite.config.browser.as_ref().is_some_and(|browser| {
                self.schema.is_none() && self.browser.database == browser.database
            })
    }

    fn fact(&self, name: &str) -> PathBuf {
        self.generated.join("facts").join(name)
    }

    pub(super) fn application_facts(&self) -> PathBuf {
        self.fact("app.rs")
    }

    pub(super) fn factories(&self) -> PathBuf {
        self.application.join("factories.rs")
    }

    /// Paths in the written crates stay relative to those crates.
    fn included(&self, path: &Path, parents: &str) -> PathBuf {
        Path::new(parents).join(
            path.strip_prefix(self.suite.base.join(".laravel-test"))
                .unwrap(),
        )
    }

    fn includes(&self) -> String {
        format!(
            "include!({:?});\ninclude!({:?});\n#[path = {:?}]\nmod app_facts;\n",
            self.included(&self.factories(), "../../.."),
            self.included(&self.generated.join("facts-revision.rs"), "../../.."),
            self.included(&self.application_facts(), "../../.."),
        )
    }

    /// The evaluator's modules and these other files of migration/unit.
    fn write_unit(&self, home: &Path, others: &[&str]) -> Result<()> {
        for name in EVALUATOR.iter().chain(others) {
            write_if_changed(&home.join(name), &self.asset(&format!("unit/{name}"))?)?;
        }
        Ok(())
    }

    /// A file of the runtime, for the laravel-rust of the application.
    fn asset(&self, asset: &str) -> Result<Vec<u8>> {
        if asset == "unit/backend.rs" {
            return rust::evaluator(self.suite, self.krate().ok().as_deref());
        }
        Ok(fs::read(self.suite.asset(asset))?)
    }

    /// `[rust] data`, as JSON: the folders of the application that only make the data of the tests.
    fn data_folders(&self) -> String {
        let rust = self.suite.config.rust.as_ref();
        serde_json::json!(rust.map_or(&[][..], |rust| &rust.data)).to_string()
    }

    /// PHP in the application, on the template's database.
    fn template_php(&self) -> Command {
        let mut command = Command::new("php");
        command
            .current_dir(&self.suite.root)
            .envs(&self.suite.config.env)
            .env("APP_ENV", "testing")
            .env("DB_CONNECTION", &self.driver)
            .env("DB_DATABASE", &self.template)
            .env("DB_URL", "")
            .env("DATABASE_URL", "")
            .envs(self.database_environment());
        command.env("LARAVEL_TEST_DATA_FOLDERS", self.data_folders());
        command
    }

    /// PHP of the runner, in the application, on the template's database.
    fn php(&self, script: &str) -> Command {
        let mut command = self.template_php();
        // As the translator: the trees of all the tests of a large project take more than PHP's own limit.
        command.args(["-d", "memory_limit=4G"]);
        command.arg(self.suite.asset(script));
        if let Some(boot) = &self.browser.boot {
            command.env("LARAVEL_TEST_BOOT", self.suite.resolve(boot));
        }
        if std::env::var_os("LARAVEL_TEST_PARSER_AUTOLOAD").is_none() {
            command.env(
                "LARAVEL_TEST_PARSER_AUTOLOAD",
                self.suite.root.join("vendor/autoload.php"),
            );
        }
        command
    }

    /// Read the application once for these inputs. The template and factories have their own
    /// stamps because the PHP events variant and the Rust events variant use them both.
    fn models(&self, write: bool) -> Result<bool> {
        if write {
            fs::create_dir_all(&self.generated)?;
            // A killed writer can leave its tempfile staging directory behind. The application
            // lock excludes any other writer here, including one extracting facts only.
            for entry in fs::read_dir(&self.generated)? {
                let entry = entry?;
                let name = entry.file_name();
                if entry.file_type()?.is_dir()
                    && name
                        .to_str()
                        .and_then(|name| name.strip_prefix(".tmp"))
                        .is_some_and(|suffix| {
                            suffix.len() == 6
                                && suffix.bytes().all(|byte| byte.is_ascii_alphanumeric())
                        })
                {
                    remove_dir(&entry.path())?;
                }
            }
        }
        let state = inputs::state(&self.suite.root);
        let sources = sources(&self.suite.root)?;
        let without_tests: String = sources
            .split_inclusive('\n')
            .filter(|line| {
                !line
                    .split_once(' ')
                    .is_some_and(|(_, path)| path.starts_with("tests/"))
            })
            .collect();
        let settings = self.application_settings()?;
        let non_tests = super::digest_text(&format!("{settings}\n{state}{without_tests}"));
        let template_mark = self.application.join("template.version");
        let known_template = fs::read_to_string(&template_mark).unwrap_or_default();
        let template_exists = self.template_exists()?;
        let schema = self.application.join("schema.sql");
        let make_template = !template_exists
            || !schema.is_file()
            || known_template
                .split_once(' ')
                .is_none_or(|(known, _)| known != non_tests);
        if make_template && !write {
            return Ok(false);
        }
        let template = if make_template {
            remove_file(&template_mark)?;
            self.make_template()?;
            // If the server lost the template, re-read any metadata that queried it.
            format!("{non_tests} {:?}", std::time::SystemTime::now())
        } else {
            known_template
        };

        let read = self.generated.join("sources.txt");
        let record = self.generated.join("inputs.txt");
        let mark = self.generated.join("inputs.version");
        let model_sources = if self.remote {
            &without_tests
        } else {
            &sources
        };
        let model_version = super::digest_text(&format!("{template}\n{model_sources}"));
        let read_models = fs::read_to_string(&mark).ok().as_deref() != Some(&model_version)
            || !record.is_file()
            || !self.generated.join("facts-revision.rs").is_file()
            || self.keeps_models() && !self.generated.join("models/src/lib.rs").is_file()
            || ["app.rs", "typed.rs", "facts.json"]
                .iter()
                .any(|name| !self.fact(name).is_file());

        let factory_mark = self.application.join("factories.version");
        let factory_tests = super::digest_text(&sources);
        let read_factories = !self.factories().is_file()
            || !self.application.join("seeders").is_dir()
            || !fs::read_to_string(&factory_mark).is_ok_and(|known| {
                known.split_once('\n').is_some_and(|(base, tests)| {
                    base == template && (self.remote || tests == factory_tests)
                })
            });

        if !write {
            return Ok(!read_models && !read_factories);
        }
        if !read_models && !read_factories && !make_template {
            self.clean_legacy()?;
            return Ok(true);
        }
        if read_models {
            let known = fs::read_to_string(&read).unwrap_or_default();
            let changed = inputs::changed(&self.suite.root, &record)
                .filter(|_| mark.is_file())
                .or_else(|| {
                    other_sources(&known, model_sources)
                        .first()
                        .map(|path| (*path).to_owned())
                });
            println!(
                "Writing the models of the application in PHP again: {}",
                changed.unwrap_or_else(|| if !template_exists && mark.is_file() {
                    format!("its database {} is gone", self.template)
                } else {
                    "its first time, or another version of this command".into()
                })
            );
            remove_file(&mark)?;
        }
        if read_factories {
            remove_file(&factory_mark)?;
        }
        std::thread::scope(|scope| {
            let factories = read_factories.then(|| scope.spawn(|| self.read_factories()));
            let models = if read_models {
                self.read_models()
            } else {
                Ok(())
            };
            let factories = factories.map_or(Ok(()), |thread| {
                thread
                    .join()
                    .unwrap_or_else(|_| bail!("The thread of the factories panicked"))
            });
            models.and(factories)
        })?;
        ensure!(
            inputs::state(&self.suite.root) == state
                && self::sources(&self.suite.root)? == sources
                && self.application_settings()? == settings,
            "The application in PHP changed while its models were written: run the command again"
        );
        if read_factories {
            fs::write(&factory_mark, format!("{template}\n{factory_tests}"))?;
        }
        if read_models {
            write_if_changed(&record, state.as_bytes())?;
            fs::write(&read, model_sources)?;
            fs::write(&mark, model_version)?;
        }
        if make_template {
            fs::write(&template_mark, template)?;
        }
        self.clean_legacy()?;
        Ok(true)
    }

    fn stamps(&self) -> Result<[String; 3]> {
        Ok([
            fs::read_to_string(self.application.join("template.version"))?,
            fs::read_to_string(self.application.join("factories.version"))?,
            fs::read_to_string(self.generated.join("inputs.version"))?,
        ])
    }

    fn application_settings(&self) -> Result<String> {
        let boot = self
            .browser
            .boot
            .as_ref()
            .map(|boot| super::digest(&self.suite.resolve(boot)))
            .transpose()?;
        let schema = self
            .schema
            .as_ref()
            .map(|schema| super::digest(schema))
            .transpose()?;
        let env = rust::php_env(self.suite);
        ensure!(
            env == self.env,
            "The environment of the application in PHP changed: run the command again"
        );
        Ok(format!(
            "{} {:?} {} {boot:?} {schema:?} {env:?}",
            env!("CARGO_PKG_VERSION"),
            self.suite.root,
            runner_digest(self.suite)?,
        ))
    }

    /// Retire the caches with the old inputs stamp. Leave the runner's crates, evidence and locks.
    fn clean_legacy(&self) -> Result<()> {
        if self.old_application.join("template.version").is_file() {
            remove_dir(&self.old_application)?;
        }
        let root = self.suite.base.join(".laravel-test");
        for name in ["data", "browser", "rust/data"] {
            let folder = root.join(name);
            let mark = folder.join("inputs.version");
            if !mark.is_file() {
                continue;
            }
            for name in ["models", "facts"] {
                remove_dir(&folder.join(name))?;
            }
            for name in [
                "template.sqlite",
                "template.sqlite-wal",
                "template.sqlite-shm",
                "template.sqlite-journal",
                "inputs.txt",
                "sources.txt",
            ] {
                remove_file(&folder.join(name))?;
            }
            remove_file(&mark)?;
            if name == "rust/data"
                && fs::read(folder.join(".gitignore")).as_deref().ok() == Some(b"*\n")
            {
                remove_file(&folder.join(".gitignore"))?;
                match fs::remove_dir(&folder) {
                    Ok(()) => (),
                    Err(error) if error.kind() == std::io::ErrorKind::DirectoryNotEmpty => (),
                    Err(error) => return Err(error.into()),
                }
            }
        }
        Ok(())
    }

    /// The database of the application, and its schema.
    fn make_template(&self) -> Result<()> {
        if self.driver == "sqlite" {
            self.migrate()?;
        } else {
            self.replace_template()?;
        }
        let schema = self.schema()?;
        // After its schema is read: what goes back between two cases is of the copies, and not of the application.
        if self.driver == "pgsql" {
            self.done(
                self.php("runner/browser-schema.php").arg("track"),
                "prepare the database of the browser tests",
            )?;
        }
        write_if_changed(&self.application.join("schema.sql"), &schema)
    }

    fn database_environment(&self) -> impl Iterator<Item = (&'static str, &String)> {
        ["DB_HOST", "DB_PORT", "DB_USERNAME", "DB_PASSWORD"]
            .into_iter()
            .filter_map(|name| self.env.get(name).map(|value| (name, value)))
    }

    /// Retire the previously recorded templates of this cache if its server changed.
    /// Drop them before rebuilding, since two addresses may reach the same server.
    fn replace_template(&self) -> Result<()> {
        let path = self.application.join("templates.json");
        let mut recorded: Vec<TemplateLocation> = match fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes)
                .context("Cannot read the template database record")?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Vec::new(),
            Err(error) => return Err(error.into()),
        };
        let endpoint = |key, default| {
            self.env
                .get(key)
                .filter(|value| !value.is_empty())
                .map_or(default, String::as_str)
                .to_owned()
        };
        let current = TemplateLocation {
            name: self.template.clone(),
            host: endpoint("DB_HOST", "127.0.0.1"),
            port: endpoint(
                "DB_PORT",
                if self.driver == "pgsql" {
                    "5432"
                } else {
                    "3306"
                },
            ),
        };
        recorded.retain(|old| {
            if old == &current || old.name != self.template {
                return old.name == self.template;
            }
            let removed = Command::new("php")
                .arg(self.suite.asset("runner/databases.php"))
                .args([&self.driver, &old.name, "--drop-template"])
                .envs(self.database_environment())
                .env("DB_HOST", &old.host)
                .env("DB_PORT", &old.port)
                .output()
                .is_ok_and(|output| output.status.success());
            if !removed {
                eprintln!(
                    "Could not retire a previous template database; it remains in the cache record."
                );
            }
            !removed
        });
        self.migrate()?;
        if !recorded.contains(&current) {
            recorded.push(current);
        }
        super::write_report(&path, &serde_json::to_value(recorded)?)
    }

    fn read_factories(&self) -> Result<()> {
        self.done(
            self.php("runner/factories.php")
                .arg(&self.suite.root)
                .arg(self.factories())
                .stdout(Stdio::null()),
            "read the factories of the application in PHP",
        )?;
        ensure!(
            self.factories().is_file() && self.application.join("seeders").is_dir(),
            "Reading the factories of the application in PHP did not write their facts"
        );
        Ok(())
    }

    fn read_models(&self) -> Result<()> {
        let stage = tempfile::tempdir_in(&self.generated)?;
        let models = stage.path().join("models");
        let facts = stage.path().join("facts");
        fs::create_dir(&facts)?;
        self.done(
            self.php("models.php")
                .arg(&self.suite.root)
                .arg(&models)
                .args(
                    self.browser.boot.iter().flat_map(|boot| {
                        ["--boot".into(), self.suite.resolve(boot).into_os_string()]
                    }),
                )
                .env(
                    "LARAVEL_TEST_BROWSER_TESTS",
                    serde_json::to_string(&self.model_tests)?,
                )
                .env(
                    "LARAVEL_TEST_MODELS_EVENTS",
                    if self.remote { "php" } else { "rust" },
                )
                .stdout(Stdio::null()),
            "write the models of the application in Rust",
        )?;
        self.done(
            self.php("runner/browser-app.php")
                .env(
                    "LARAVEL_TEST_MODELS_EVENTS",
                    if self.remote { "php" } else { "rust" },
                )
                .arg(&self.suite.root)
                .arg(&models)
                .arg(&facts),
            "read the application in PHP",
        )?;
        ensure!(
            ["app.rs", "typed.rs", "facts.json"]
                .iter()
                .all(|name| facts.join(name).is_file()),
            "Reading the application in PHP did not write its facts"
        );
        let revision = sync_generated(
            &facts,
            &self.generated.join("facts"),
            &self.other_variant.join("facts"),
        )?;
        write_if_changed(
            &self.generated.join("facts-revision.rs"),
            format!("// Application facts: {revision}\n").as_bytes(),
        )?;
        // suite rust only reads the facts. A browser run against PHP can reuse these Rust models.
        if self.keeps_models() {
            let revision = sync_generated(
                &models,
                &self.generated.join("models/src"),
                &self.other_variant.join("models/src"),
            )?;
            write_if_changed(&self.generated.join("models/src/lib.rs"), format!("// Written by `cargo laravel-test suite browser`. Models: {revision}\n#![recursion_limit = \"512\"] // a json! with a whole configuration\npub mod connections;\npub mod dates;\npub mod enums;\npub mod fake;\npub mod models;\n{}", if self.remote { "pub mod backend;\n" } else { "" }).as_bytes())?;
        } else {
            // A facts-only refresh cannot stamp models left by a previous browser run as current.
            remove_dir(&self.generated.join("models"))?;
        }
        Ok(())
    }

    fn done(&self, command: &mut Command, what: &str) -> Result<()> {
        let status = command.status().context("Cannot start php")?;
        ensure!(
            status.success(),
            "Cannot {what}: the tests would run on old models. See the error above"
        );
        Ok(())
    }

    /// Whether the database of the models is there: somebody may have dropped it, or made the server again. With
    /// `suite_tables` it is an error that the suite's database has none.
    fn template_exists(&self) -> Result<bool> {
        if self.driver == "sqlite" {
            return Ok(Path::new(&self.template).is_file());
        }
        let suite = &self.suite.config.database;
        let mut command = Command::new("php");
        command
            .arg(self.suite.asset("runner/databases.php"))
            .args([&self.driver, &self.template]);
        if self.suite_tables {
            command.arg(suite);
        }
        command.envs(self.database_environment());
        let output = command
            .stderr(Stdio::inherit())
            .output()
            .context("Cannot start php")?;
        ensure!(
            output.status.success(),
            "Cannot ask the database server of the tests ({}) for its databases. See the error above",
            self.driver
        );
        let answer = String::from_utf8_lossy(&output.stdout);
        let mut lines = answer.lines();
        let there = lines.next() == Some("there");
        let lacks = match lines.next() {
            Some("missing") => "does not exist",
            Some("empty") => "has no table",
            _ => return Ok(there),
        };
        bail!(
            "The suite's database {suite} {lacks}, and `suite rust` takes the tables of the application from it. Fill it with the application's migrations (in {}: DB_DATABASE={suite} php artisan migrate --env=testing, with --seed if its tests start with rows), or give the tables in [rust] schema",
            self.suite.root.display()
        )
    }

    fn migrate(&self) -> Result<()> {
        if let Some(database) = &self.browser.database {
            ensure!(
                self.driver == "pgsql",
                "[browser] database is of PostgreSQL"
            );
            return self.done(
                self.php("runner/browser-schema.php")
                    .arg("copy")
                    .arg(database),
                "copy the database of the project",
            );
        }
        if let Some(schema) = &self.schema {
            return self.done(
                self.php("runner/browser-schema.php")
                    .arg("load")
                    .arg(schema),
                "load [rust] schema",
            );
        }
        if self.driver == "sqlite" {
            let _ = fs::remove_file(&self.template);
            fs::write(&self.template, b"")?;
        } else {
            self.done(
                self.php("runner/browser-schema.php").arg("create"),
                "create the database of the browser tests",
            )?;
        }
        let output = self
            .template_php()
            .args(["artisan", "migrate:fresh", "--force", "--no-interaction"])
            .args(match &self.suite.config.template {
                Some(template) => match (&template.seeder, template.seed) {
                    (Some(seeder), _) => vec!["--seed".to_owned(), format!("--seeder={seeder}")],
                    (None, true) => vec!["--seed".to_owned()],
                    _ => Vec::new(),
                },
                None => Vec::new(),
            })
            .output()
            .context("Cannot start php")?;
        // Laravel makes a database that is missing when it may ask, and --force doesn't.
        ensure!(
            output.status.success(),
            "Cannot migrate {}: {}{}",
            self.template,
            String::from_utf8_lossy(&output.stdout).trim(),
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(())
    }

    fn schema(&self) -> Result<Vec<u8>> {
        if self.driver == "pgsql" {
            return rust::dump(&self.env, &self.template, true);
        }
        let output = self.php("runner/browser-schema.php").output()?;
        ensure!(
            output.status.success(),
            "Cannot read the schema: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
        Ok(output.stdout)
    }

    /// The files of `[browser] tests` in Rust, and the cases of those of `only`.
    fn translate(&self, tests: &[String], only: &[String]) -> Result<Vec<Case>> {
        let target = self.home.join("tests");
        fs::create_dir_all(&target)?;
        let mut files = Vec::new();
        for path in tests {
            test_files(&self.suite.root, path, &mut files);
        }
        files.sort();
        files.dedup();
        ensure!(!files.is_empty(), "No test file in [browser] tests");
        let config = self.home.join("translate.json");
        let helpers = self.browser_helpers();
        fs::write(
            &config,
            serde_json::to_vec(
                &json!({"target": target, "files": files, "helpers": helpers, "sources": self.suite.config.translate.sources, "facts": self.fact("facts.json"), "helper_names": self.helper_names()?}),
            )?,
        )?;
        let mut command = self.php("browser-data.php");
        self.done(command.arg(&config), "translate the browser tests")?;
        let manifest: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(target.join("manifest.json"))?)?;
        let written: BTreeSet<&str> = manifest
            .values()
            .filter_map(|row| row["file"].as_str())
            .collect();
        remove_others(&target, &target, &written)?;
        let mut cases = Vec::new();
        for (index, (file, row)) in manifest.iter().enumerate() {
            if !source::selected(only, file) {
                continue;
            }
            for case in row["cases"].as_array().into_iter().flatten() {
                let text = |key: &str| case[key].as_str().map(str::to_owned);
                let line = case["line"].as_i64().unwrap_or_default();
                let name = text("pest_name").unwrap_or_else(|| format!("the test at line {line}"));
                let engine = text("engine").unwrap_or_default();
                let mut one = Case {
                    file: file.clone(),
                    name,
                    test: None,
                    reason: None,
                    kind: Kind::Review,
                    engine,
                };
                match (text("status").as_deref(), text("data").as_deref()) {
                    (Some("inactive"), _) => {
                        one.kind = Kind::Inactive;
                        one.reason = Some(format!(
                            "Pest skips it: {}",
                            text("reason").unwrap_or_default()
                        ));
                    }
                    (Some("generated"), Some("php")) => {
                        one.kind = Kind::Php;
                        one.reason = text("data_reason");
                    }
                    (Some("generated"), _) if text("setup").is_some() && !self.has_set_up()? => {
                        one.kind = Kind::Php;
                        one.reason = text("setup").map(|setup| {
                            format!("{setup}, which the helper TestCase::setUp would do in Rust")
                        });
                    }
                    (Some("generated"), _) => {
                        one.kind = Kind::Rust;
                        one.test = Some(format!(
                            "f{index}__{}",
                            text("rust").context("a case without its test")?
                        ));
                    }
                    _ => {
                        one.reason = Some(format!("review: {}", text("reason").unwrap_or_default()))
                    }
                }
                cases.push(one);
            }
        }
        Ok(cases)
    }

    /// The files in Rust of these cases, which both crates include, by their hash.
    fn translated(&self, cases: &[Case]) -> Result<BTreeMap<String, String>> {
        let tests = self.home.join("tests");
        let manifest: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(tests.join("manifest.json"))?)?;
        let mut files = BTreeMap::new();
        for case in cases.iter().filter(|case| case.test.is_some()) {
            if files.contains_key(&case.file) {
                continue;
            }
            if let Some(file) = manifest[&case.file]["file"].as_str() {
                files.insert(case.file.clone(), super::digest(&tests.join(file))?);
            }
        }
        Ok(files)
    }

    /// Whether the project's Rust helpers do what the class of its tests does before each one.
    /// The names of the helpers in Rust: `("TestCase::staff", staff)`. The translation leaves those to them.
    fn helper_names(&self) -> Result<BTreeSet<String>> {
        let Some(path) = self.helpers_file() else {
            return Ok(BTreeSet::new());
        };
        let text = fs::read_to_string(self.suite.resolve(path))?;
        Ok(text
            .split("(\"")
            .skip(1)
            .filter_map(|rest| rest.split_once("\","))
            .map(|(name, _)| name)
            .filter(|name| {
                name.contains("::")
                    && name
                        .bytes()
                        .all(|b| b == b':' || b == b'_' || b.is_ascii_alphanumeric())
            })
            .map(str::to_owned)
            .collect())
    }

    fn has_set_up(&self) -> Result<bool> {
        Ok(match self.helpers_file() {
            Some(path) => {
                fs::read_to_string(self.suite.resolve(path))?.contains("\"TestCase::setUp\"")
            }
            None => false,
        })
    }

    fn helpers_file(&self) -> Option<&PathBuf> {
        self.browser.helpers.as_ref().or(self
            .suite
            .config
            .rust
            .as_ref()
            .and_then(|rust| rust.helpers.as_ref()))
    }

    /// Whether the helpers of the project use its application in Rust: then the tests of the one in PHP link it
    /// too, and what a helper does to the data of a test is the same on both sides.
    fn helped(&self) -> Result<bool> {
        let Some(path) = self.helpers_file() else {
            return Ok(false);
        };
        let path = self.suite.resolve(path);
        let mut pending = vec![path.with_extension("")];
        let mut files = vec![path];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                if entry.path().is_dir() {
                    pending.push(entry.path());
                } else {
                    files.push(entry.path());
                }
            }
        }
        for file in files {
            let text = fs::read_to_string(file)?;
            if text
                .match_indices("app::")
                .any(|(at, _)| !text[..at].ends_with(|c: char| c == '_' || c.is_alphanumeric()))
            {
                return Ok(self.krate().is_ok());
            }
        }
        Ok(false)
    }

    fn browser_helpers(&self) -> Vec<String> {
        let mut helpers = self.suite.config.translate.helpers.clone();
        let pest = "tests/Pest.php".to_owned();
        if !helpers.contains(&pest) && self.suite.root.join(&pest).is_file() {
            helpers.push(pest);
        }
        helpers
    }

    fn database_url(&self, database: &str) -> String {
        if self.driver == "sqlite" {
            return format!("sqlite://{database}?mode=rwc&busy_timeout=10000");
        }
        rust::database_url(&self.env, &self.driver, database)
    }

    fn krate(&self) -> Result<PathBuf> {
        let path = self
            .browser
            .krate
            .as_ref()
            .or(self.suite.config.rust.as_ref().map(|rust| &rust.krate))
            .context("Give the crate of the application in Rust in [browser] crate")?;
        self.suite
            .resolve(path)
            .canonicalize()
            .context("The crate of [browser] does not exist")
    }

    fn write_crate(&self, side: Side, cases: &[Case]) -> Result<()> {
        let home = self.home.join(side.name());
        fs::create_dir_all(home.join("tests"))?;
        self.write_unit(&home, &RUNTIME)?;
        self.write_unit(&home, &["browser.rs", "inputs.rs"])?;
        for name in [
            "browser-runtime.rs",
            "browser-try.rs",
            "browser-ops.rs",
            "browser-accessibility.rs",
        ] {
            write_if_changed(&home.join(name), &self.asset(name)?)?;
        }
        write_if_changed(&home.join("typed.rs"), self.typed(side)?.as_bytes())?;
        rust::write_signatures(self.suite, &home)?;
        let app_jobs = match side {
            Side::Rust => "pub use laravel_test_jobs::*;\n".to_owned(),
            Side::Php => super::jobs::table(self.suite, None)?,
        };
        write_if_changed(&home.join("app_jobs.rs"), app_jobs.as_bytes())?;
        write_if_changed(&home.join("build.rs"), BUILD.as_bytes())?;

        let feature = self.feature();
        let mut large = Vec::new();
        if side == Side::Php {
            large.push("laravel-test-models".to_owned());
        }
        if side == Side::Rust || self.helped()? {
            large.push(rust::app_package(&self.krate()?)?.0);
        }
        let (application, laravel) = match side {
            Side::Php => {
                let laravel = self.models_crate(feature)?;
                let models = self.included(&self.generated.join("models"), "../..");
                let written = format!(
                    "{{ package = \"laravel-test-models\", path = {:?} }}",
                    models.display().to_string()
                );
                let application = if self.helped()? {
                    let krate = self.krate()?;
                    format!(
                        "app = {{ package = {:?}, path = {:?} }}\nwritten = {written}",
                        rust::app_package(&krate)?.0,
                        krate.display().to_string()
                    )
                } else {
                    format!("app = {written}")
                };
                (application, laravel)
            }
            Side::Rust => {
                let krate = self.krate()?;
                let (package, laravel) = rust::app_package(&krate)?;
                super::jobs::write_crate(
                    self.suite,
                    &krate,
                    &home,
                    &format!(
                        "app = {{ package = {package:?}, path = {:?} }}\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false }}\n",
                        krate.display().to_string()
                    ),
                )?;
                (
                    format!(
                        "app = {{ package = {package:?}, path = {:?} }}",
                        krate.display().to_string()
                    ),
                    laravel,
                )
            }
        };
        let cargo = format!(
            "# Written by `cargo laravel-test suite browser`.\n[package]\nname = \"laravel-test-browser-{side}\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = \"build.rs\"\n\n[features]\ndefault = [{default}]\nphp = []\ndirect = []\n\n[dependencies]\n{jobs}{application}\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false, features = [\"{feature}\"] }}\nlaravel_http = {{ package = \"laravel-rust-http\", version = \"*\" }}\nlaravel_queue = {{ package = \"laravel-rust-queue\", version = \"*\", default-features = false }}\nlaravel_core = {{ package = \"laravel-rust-core\", version = \"*\" }}\nlaravel-testing-rs = {{ {testing} }}\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"net\", \"io-util\", \"time\", \"sync\"] }}\nregex = \"1\"\nserde = \"1\"\nserde_json = \"1\"\n\n[lib]\npath = \"src/lib.rs\"\n\n[[test]]\nname = \"suite\"\npath = \"tests/suite.rs\"\n\n[profile.dev]\ndebug = \"line-tables-only\"\n\n# The browser takes nearly all the time of a case: more than this only makes the first build longer.\n[profile.dev.package.\"*\"]\nopt-level = 1\n\n# They are most of what is compiled, and wait for the database.\n{large}{jobs_profile}[workspace]\n",
            large = large
                .iter()
                .map(|package| format!(
                    "[profile.dev.package.{package:?}]\nopt-level = 0\ndebug = false\n\n"
                ))
                .collect::<String>(),
            side = side.name(),
            jobs = if side == Side::Rust {
                super::jobs::DEPENDENCY
            } else {
                ""
            },
            jobs_profile = if side == Side::Rust {
                super::jobs::PROFILE
            } else {
                ""
            },
            default = if side == Side::Php { "\"php\"" } else { "" },
            testing = testing_package(),
        );
        let other = fs::read(home.join("Cargo.toml")).ok().as_deref() != Some(cargo.as_bytes());
        write_if_changed(&home.join("Cargo.toml"), cargo.as_bytes())?;
        // laravel-rust makes its test databases again when the crate that has the migrations compiles again.
        match side {
            Side::Php => write_if_changed(
                &home.join("src/lib.rs"),
                b"// Written by `cargo laravel-test suite browser`.\n",
            )?,
            Side::Rust => {
                let schema = self.included(&self.application.join("schema.sql"), "../../..");
                write_if_changed(
                    &home.join("migrations/2000_01_01_000000_load_schema.rs"),
                    format!("//! The tables of the application in PHP, with the rows that it starts with (schema.sql).\n\npub async fn migrate(tx: &mut laravel::db::Transaction<'_>) -> laravel::Result<()> {{\n    tx.query(laravel::db::AssertSqlSafe(include_str!({schema:?}))).unprepared().await?;\n\n    Ok(())\n}}\n").as_bytes(),
                )?;
                remove_file(&home.join("schema.sql"))?;
                rust::write_library(&home, &self.krate()?)?;
            }
        }
        // The versions of the application in Rust, on both sides: with others it would compile twice.
        if let Ok(krate) = self.krate()
            && krate.join("Cargo.lock").is_file()
            && (other || !home.join("Cargo.lock").is_file())
        {
            fs::copy(krate.join("Cargo.lock"), home.join("Cargo.lock"))?;
        }
        write_if_changed(
            &home.join("tests/suite.rs"),
            self.suite_rs(side, cases)?.as_bytes(),
        )?;
        for name in ["app.rs", "factories.rs"] {
            remove_file(&home.join(name))?;
        }
        Ok(())
    }

    fn feature(&self) -> &'static str {
        match self.driver.as_str() {
            "pgsql" => "database-postgres",
            "sqlite" => "database-sqlite",
            _ => "database-mysql",
        }
    }

    /// The crate of the models that models.php writes, and the laravel-rust that it uses.
    fn models_crate(&self, feature: &str) -> Result<String> {
        let laravel = self
            .krate()
            .and_then(|krate| rust::app_package(&krate))
            .map_or_else(|_| LARAVEL.to_owned(), |(_, laravel)| laravel);
        write_if_changed(
            &self.generated.join("models/Cargo.toml"),
            format!("# Written by `cargo laravel-test suite`.\n[package]\nname = \"laravel-test-models\"\nversion = \"0.0.0\"\nedition = \"2024\"\npublish = false\n\n[dependencies]\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false, features = [\"{feature}\"] }}\nserde = {{ version = \"1\", features = [\"derive\"] }}\nserde_json = \"1\"\n\n[workspace]\n").as_bytes(),
        )?;
        Ok(laravel)
    }

    /// The crate of the process that makes the rows of `suite test` (unit/data.rs).
    fn write_data(&self) -> Result<()> {
        let home = self.home.join("process");
        fs::create_dir_all(home.join("src"))?;
        self.write_unit(&home, &RUNTIME)?;
        self.write_unit(&home, &["data.rs"])?;
        let typed = self.included(&self.fact("typed.rs"), "../..");
        write_if_changed(
            &home.join("typed.rs"),
            format!("include!({typed:?});\n").as_bytes(),
        )?;
        rust::write_signatures(self.suite, &home)?;
        write_if_changed(
            &home.join("app_jobs.rs"),
            super::jobs::table(self.suite, None)?.as_bytes(),
        )?;
        write_if_changed(&home.join("build.rs"), BUILD.as_bytes())?;
        write_if_changed(
            &home.join("src/main.rs"),
            &[
                &b"// Written by `cargo laravel-test suite`: the models of the application, for the rows of its tests.\n#![allow(private_interfaces, dead_code, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens, unused_imports, unreachable_code, unused_must_use, non_snake_case, clippy::all)]\ninclude!(\"../runtime.rs\");\ninclude!(\"../testing.rs\");\ninclude!(\"../backend.rs\");\ninclude!(\"../signatures.rs\");\n#[path = \"../app_jobs.rs\"]\npub mod app_jobs;\n#[path = \"../data.rs\"]\nmod data;\nuse data::browser_data;\nfn main() -> Result<()> {\n    data::main()\n}\nuse app as php_models;\nuse app::models;\npub static PHP_FUNCTIONS: &[&str] = &[];\n"[..],
                self.includes().as_bytes(),
                rust::helpers_module(None).as_bytes(),
            ]
            .concat(),
        )?;
        let feature = self.feature();
        let laravel = self.models_crate(feature)?;
        let models = self.included(&self.generated.join("models"), "../..");
        for name in ["app.rs", "factories.rs"] {
            remove_file(&home.join(name))?;
        }
        write_if_changed(
            &home.join("Cargo.toml"),
            format!("# Written by `cargo laravel-test suite`.\n[package]\nname = \"laravel-test-data\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = \"build.rs\"\n\n[features]\ndefault = [\"php\", \"events\"]\nphp = []\ndirect = []\nevents = []\n\n[dependencies]\napp = {{ package = \"laravel-test-models\", path = {models:?} }}\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false, features = [\"{feature}\"] }}\nlaravel_http = {{ package = \"laravel-rust-http\", version = \"*\" }}\nlaravel_queue = {{ package = \"laravel-rust-queue\", version = \"*\", default-features = false }}\nlaravel_core = {{ package = \"laravel-rust-core\", version = \"*\" }}\nrustix = {{ version = \"1\", features = [\"net\"] }}\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"net\", \"io-util\", \"time\", \"sync\"] }}\nregex = \"1\"\nserde = \"1\"\nserde_json = \"1\"\n\n[profile.dev]\ndebug = \"line-tables-only\"\nopt-level = 1\n\n[profile.dev.package.\"*\"]\nopt-level = 2\n\n# They are most of what is compiled, and wait for the database.\n[profile.dev.package.laravel-test-models]\nopt-level = 0\ndebug = false\n\n[workspace]\n").as_bytes(),
        )
    }

    /// typed.rs without what the models of this side lack, as an earlier build found.
    fn typed(&self, side: Side) -> Result<String> {
        let typed = fs::read_to_string(self.fact("typed.rs"))?;
        let missing = self.missing(side)?;
        if side == Side::Php {
            return Ok(without(&typed, &missing).replace("app::enums", "crate::php_models::enums"));
        }
        let typed = located(&typed, &app_models(&self.krate()?)?).0;
        // The rows of the factories of PHP go in through the model, whether it has a factory in Rust or not.
        let bare = missing
            .keys()
            .filter(|item| item.starts_with("the factory of "))
            .fold(without(&typed, &missing), |typed, item| {
                typed.replace(
                    &format!("    gap: Some(\"the application in Rust lacks {item}\");"),
                    "    gap: None;",
                )
            });
        Ok(bare)
    }

    fn missing_file(&self, side: Side) -> PathBuf {
        self.home.join(format!("missing-{}.json", side.name()))
    }

    /// What the crate of this side lacks of typed.rs: the item => what rustc says. It holds while the
    /// application's own source is the same.
    fn missing(&self, side: Side) -> Result<BTreeMap<String, String>> {
        let Ok(text) = fs::read(self.missing_file(side)) else {
            return Ok(BTreeMap::new());
        };
        let known: Value = serde_json::from_slice(&text)?;
        if known["source"].as_str() != Some(self.source(side)?.as_str()) {
            return Ok(BTreeMap::new());
        }
        Ok(serde_json::from_value(known["missing"].clone())?)
    }

    /// A digest of the models of this side.
    fn source(&self, side: Side) -> Result<String> {
        let root = match side {
            Side::Php => self.generated.join("models/src"),
            Side::Rust => self.krate()?.join("src"),
        };
        let mut hash = String::new();
        let mut pending = vec![root];
        while let Some(folder) = pending.pop() {
            let mut entries: Vec<PathBuf> = fs::read_dir(&folder)?
                .flatten()
                .map(|entry| entry.path())
                .collect();
            entries.sort();
            for path in entries {
                if path.is_dir() {
                    pending.push(path);
                } else {
                    hash.push_str(&super::digest(&path)?);
                }
            }
        }
        hash.push_str(&super::digest(&self.fact("typed.rs"))?);
        use sha2::Digest;
        Ok(super::hex(&sha2::Sha256::digest(hash)))
    }

    fn suite_rs(&self, side: Side, cases: &[Case]) -> Result<String> {
        let tests = self.home.join("tests");
        let mut out = String::from(
            "// Written by `cargo laravel-test suite browser`: the translated browser tests and what runs them.\n#![recursion_limit = \"512\"]\n#![allow(dead_code, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens, unused_imports, unreachable_code, unused_must_use, non_snake_case, clippy::all)]\ninclude!(\"../runtime.rs\");\ninclude!(\"../testing.rs\");\ninclude!(\"../backend.rs\");\ninclude!(\"../signatures.rs\");\n#[path = \"../app_jobs.rs\"]\npub mod app_jobs;\ninclude!(\"../browser-runtime.rs\");\ninclude!(\"../browser-try.rs\");\ninclude!(\"../browser-ops.rs\");\ninclude!(\"../browser-accessibility.rs\");\ninclude!(\"../browser.rs\");\n#[path = \"../inputs.rs\"]\nmod inputs;\nuse laravel_testing::{TestApp, laravel_browser};\n",
        );
        out.push_str(&self.includes());
        match side {
            Side::Php if self.helped()? => {
                out.push_str("use written as php_models;\nuse written::models;\n")
            }
            Side::Php => out.push_str("use app as php_models;\nuse app::models;\n"),
            Side::Rust => {
                let typed = fs::read_to_string(self.fact("typed.rs"))?;
                let uses = located(&typed, &app_models(&self.krate()?)?).1;
                out.push_str(&models_module(&self.krate()?, &uses)?);
            }
        }
        writeln!(
            out,
            "include!({:?});",
            tests.join("engines.rs").display().to_string()
        )?;
        writeln!(
            out,
            "mod enums {{\n    use super::*;\n    include!({:?});\n}}",
            tests.join("enums.rs").display().to_string()
        )?;
        out.push_str("\n// What a function that several tests call takes of the test.\n#[cfg(direct_engine)]\ntype EnginePage = laravel_testing::direct::Page;\n#[cfg(direct_engine)]\ntype EngineApp = laravel_testing::direct::TestApp;\n\n// The steps of the data have no process: the evaluator answers them.\nfn services(_: &impl Sized) -> Result<Application> {\n    Application::for_case()\n}\n\n/// A text that the test computed, for a step that waits.\nfn late_text(value: Value) -> Result<&'static str> {\n    Ok(Box::leak(browser_string(value)?.into_boxed_str()))\n}\n\n/// A value inside a text, as PHP writes it there.\nfn late_part(value: Value) -> Result<String> {\n    rust_backend::string(&value)\n}\n\n/// A selector with a computed value, of the shapes that both engines read the same way.\n#[cfg(direct_engine)]\nuse laravel_testing::direct::checked;\n#[cfg(not(direct_engine))]\nfn checked<S: AsRef<str>>(selector: S, forms: &[&str]) -> S {\n    laravel_testing::direct::checked(selector, forms)\n}\n");
        let helpers = self
            .helpers_file()
            .map(|path| self.suite.resolve(path).canonicalize())
            .transpose()
            .context("The file of Rust helpers does not exist")?;
        out.push_str(&rust::helpers_module(helpers.as_deref()));
        let configures = match &helpers {
            Some(path) => fs::read_to_string(path)?.contains("pub fn configure("),
            None => false,
        };
        if side == Side::Php {
            out.push_str(&self.settings()?);
        }
        if side == Side::Php && !self.helped()? {
            // Only its database and its key: the pages are of PHP.
            let stores: String = OWN_STORES
                .iter()
                .map(|(name, value)| format!(", ({name:?}, {value:?})"))
                .collect();
            write!(
                out,
                "pub const CONFIGURE: Option<rust_backend::Configure> = None;\npub fn application() -> laravel::foundation::ApplicationBuilder {{\n    laravel::Application::configure().for_testing(env!(\"CARGO_MANIFEST_DIR\")).with_envs([(\"APP_KEY\", php_env::APP_KEY.unwrap_or_default()){stores}])\n}}\n"
            )?;
        } else {
            writeln!(
                out,
                "pub const CONFIGURE: Option<rust_backend::Configure> = {};",
                if configures {
                    "Some(helpers::configure)"
                } else {
                    "None"
                }
            )?;
            let mut env = self
                .suite
                .config
                .rust
                .as_ref()
                .map(|rust| rust.env.clone())
                .unwrap_or_default();
            env.extend(self.browser.env.clone());
            // What the test encrypts, the application reads.
            if let Some(key) = rust::php_test_value(self.suite, "APP_KEY") {
                env.entry("APP_KEY".into()).or_insert(key);
            }
            let database = if self.driver == "sqlite" {
                self.home.join("rust.sqlite").display().to_string()
            } else {
                format!("{}_browser_rust", self.suite.config.database)
            };
            env.entry("DATABASE_URL".into())
                .or_insert_with(|| self.database_url(&database));
            if side == Side::Php {
                // Each case has its own.
                env.remove("DATABASE_URL");
                // It serves no page, and the stores of PHP may have other names.
                for (name, value) in OWN_STORES {
                    env.insert(name.into(), value.into());
                }
            }
            let mut envs = String::new();
            for (name, value) in &env {
                write!(envs, "({name:?}, {value:?}), ")?;
            }
            let application = self
                .browser
                .application
                .clone()
                .or(self
                    .suite
                    .config
                    .rust
                    .as_ref()
                    .map(|rust| rust.application.clone()))
                .unwrap_or_else(rust::application);
            if side == Side::Rust {
                writeln!(
                    out,
                    "pub fn application() -> laravel::foundation::ApplicationBuilder {{\n    {application}()\n        .with_migrations(laravel_test_browser_rust::schema()){dumps}\n        .refresh_database()\n        .with_envs(rust_backend::relayed(&[{envs}]))\n}}\n",
                    dumps = rust::with_dumps(&self.krate()?, "laravel_test_browser_rust")
                )?;
            } else {
                // The database of the case is a copy that the server reads: nothing makes it again, as the tests of
                // the application in Rust do. What it configures comes with its crate, and wants its environment.
                writeln!(
                    out,
                    "pub fn application() -> laravel::foundation::ApplicationBuilder {{\n    laravel::Application::configure().for_testing(env!(\"CARGO_MANIFEST_DIR\")).with_envs([{envs}])\n}}\n"
                )?;
            }
        }
        let manifest: BTreeMap<String, Value> =
            serde_json::from_slice(&fs::read(tests.join("manifest.json"))?)?;
        let mut functions: BTreeSet<String> = BTreeSet::new();
        let project = tests.join("project.rs");
        let shared = source::file_php_uses(&fs::read_to_string(&project)?)?;
        writeln!(
            out,
            "// The helpers of the project that several files call.\n#[rustfmt::skip]\nmod project {{\n    use super::*;\n    const PHP_FILE: usize = {};\n    include!({:?});\n}}",
            manifest.len(),
            project.display().to_string()
        )?;
        for (index, (path, row)) in manifest.iter().enumerate() {
            let Some(file) = row["file"].as_str() else {
                continue;
            };
            let code = fs::read_to_string(tests.join(file))?;
            ensure!(
                row["rust_sha256"].as_str() == Some(super::digest(&tests.join(file))?.as_str()),
                "{file} is not as it was translated: remove it and run the command again"
            );
            functions.extend(source::file_php_functions(&code)?);
            let mut uses = source::file_php_uses(&code)?;
            uses.extend(shared.iter().cloned());
            uses.sort();
            uses.dedup();
            // The file as it is: both crates include the same bytes.
            writeln!(
                out,
                "// {path}\n#[rustfmt::skip]\nmod f{index} {{\n    use super::*;\n    const PHP_FILE: usize = {index};\n    pub const PHP_USES: &[&str] = &{uses:?};\n    include!({:?});\n}}",
                tests.join(file).display().to_string()
            )?;
            for case in cases.iter().filter(|case| case.file == *path) {
                let Some(test) = &case.test else { continue };
                let function = test
                    .split_once("__")
                    .map_or(test.as_str(), |(_, function)| function);
                writeln!(
                    out,
                    "#[test]\nfn {test}() {{\n    browser_data::run({test:?}, {:?}, f{index}::PHP_USES, |app| Box::pin(f{index}::{function}(app)));\n}}",
                    case.name
                )?;
            }
        }
        out.push_str(&rust::functions_table(&functions));
        Ok(out)
    }

    /// Where the lanes of the application in PHP are.
    fn settings(&self) -> Result<String> {
        let server = self.home.join("browser-server.php");
        write_if_changed(
            &server,
            &fs::read(self.suite.asset("runner/browser-server.php"))?,
        )?;
        let lanes = self.home.join("lanes");
        fs::create_dir_all(&lanes)?;
        let mut env = String::new();
        let mut names: BTreeMap<String, String> = self
            .suite
            .phpunit
            .variables()
            .into_iter()
            .map(|(name, value, _)| (name, value))
            .collect();
        names.extend(self.suite.config.env.clone());
        names.insert("DB_CONNECTION".into(), self.driver.clone());
        // The server of the databases that this command makes.
        for name in ["DB_HOST", "DB_PORT", "DB_USERNAME", "DB_PASSWORD"] {
            if let Some(value) = self.env.get(name) {
                names.insert(name.into(), value.clone());
            }
        }
        for name in ["DB_DATABASE", "DB_URL", "DATABASE_URL", "APP_ENV"] {
            names.remove(name);
        }
        for (name, value) in &names {
            write!(env, "({name:?}, {value:?}), ")?;
        }
        let lane = if self.driver == "sqlite" {
            format!(
                "format!(\"{{}}/{{number}}.sqlite\", {:?})",
                self.home.display().to_string()
            )
        } else {
            "format!(\"{TEMPLATE}_{number}\")".to_owned()
        };
        let marked = self.database_url("\u{1}");
        let (before, after) = marked.split_once('\u{1}').context("a database URL")?;
        Ok(format!(
            "mod settings {{\n    pub const DRIVER: &str = {:?};\n    pub const TEMPLATE: &str = {:?};\n    pub const ROOT: &str = {:?};\n    pub const LANES: &str = {:?};\n    pub const SERVER: &str = {:?};\n    pub const INPUTS: &str = {:?};\n    pub static ENV: &[(&str, &str)] = &[{env}];\n    pub fn lane(number: usize) -> String {{\n        {lane}\n    }}\n    pub fn database_url(database: &str) -> String {{\n        format!(\"{{}}{{database}}{{}}\", {before:?}, {after:?})\n    }}\n}}\n",
            self.driver,
            self.template,
            self.suite.root.display().to_string(),
            lanes.display().to_string(),
            server.display().to_string(),
            self.included(&self.generated.join("inputs.txt"), "../.."),
        ))
    }

    fn cargo(&self, side: Side) -> Result<Command> {
        let mut command = Command::new("cargo");
        command
            .current_dir(self.home.join(side.name()))
            .args(["test", "--quiet", "--test", "suite"])
            .env("CARGO_TARGET_DIR", self.home.join("target"));
        if engine()? == "direct" {
            command.args(["--features", "direct"]);
        }
        Ok(command)
    }

    /// Compiles a side. What the application's own models lack of typed.rs is left out and said by the
    /// cases that need it: one state that isn't written yet must not stop the others.
    fn build(&self, side: Side) -> Result<()> {
        println!("Compiling the tests for {}.", side.application());
        self.fit(side, &self.home.join(side.name()).join("typed.rs"), &|| {
            self.cargo(side)
        })
    }

    /// Compiles with `cargo` until typed.rs has only what the models of the side have.
    pub(super) fn fit(
        &self,
        side: Side,
        typed: &Path,
        cargo: &dyn Fn() -> Result<Command>,
    ) -> Result<()> {
        for _ in 0..4 {
            let output = cargo()?
                .args(["--no-run", "--message-format=json"])
                .stderr(Stdio::inherit())
                .output()
                .context("Cannot start cargo")?;
            if output.status.success() {
                return Ok(());
            }
            let (found, others) = self.lacking(typed, &String::from_utf8_lossy(&output.stdout))?;
            if found.is_empty() {
                bail!(
                    "The tests do not compile for {}:\n{}",
                    side.application(),
                    others.join("\n")
                );
            }
            let mut missing = self.missing(side)?;
            for (item, why) in found {
                println!("{} lacks {item}: {why}", side.application());
                missing.insert(item, why);
            }
            fs::write(
                self.missing_file(side),
                serde_json::to_vec_pretty(
                    &json!({"source": self.source(side)?, "missing": missing}),
                )?,
            )?;
            write_if_changed(typed, self.typed(side)?.as_bytes())?;
        }
        bail!(
            "The models of {} do not fit those of the application in PHP: see what they lack above",
            side.application()
        )
    }

    /// The items of typed.rs that rustc complains about, and its other errors.
    fn lacking(
        &self,
        typed: &Path,
        messages: &str,
    ) -> Result<(BTreeMap<String, String>, Vec<String>)> {
        let typed = fs::read_to_string(typed)?;
        let lines: Vec<&str> = typed.lines().collect();
        let mut found = BTreeMap::new();
        let mut others = Vec::new();
        for message in messages
            .lines()
            .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        {
            let message = &message["message"];
            if message["level"] != "error" {
                continue;
            }
            fn spans<'v>(span: &'v Value, all: &mut Vec<&'v Value>) {
                all.push(span);
                if span["expansion"].is_object() {
                    spans(&span["expansion"]["span"], all);
                }
            }
            let mut all = Vec::new();
            for span in message["spans"].as_array().into_iter().flatten() {
                spans(span, &mut all);
            }
            all.retain(|span| {
                span["file_name"]
                    .as_str()
                    .is_some_and(|name| name.ends_with("typed.rs"))
            });
            let item = all.iter().find_map(|span| {
                lines
                    .get(span["line_start"].as_u64()? as usize - 1)?
                    .split_once("//@ ")
                    .map(|(_, item)| item.to_owned())
            });
            let said = message["message"].as_str().unwrap_or_default().to_owned();
            // The macro asks for the factory, or the type is no model there (a `join_row`): its line
            // is the first of the model.
            let factory = said.contains("named `factory` found");
            let item = item.or_else(|| {
                all.iter().find_map(|span| {
                    lines
                        .get(span["line_start"].as_u64()? as usize)?
                        .split_once("//@ the model ")
                        .map(|(_, model)| {
                            if factory {
                                format!("the factory of {model}")
                            } else {
                                format!("the model {model}")
                            }
                        })
                })
            });
            match item {
                Some(item) => {
                    found.entry(item).or_insert(said);
                }
                None if said.starts_with("aborting due to") || said.contains("previous error") => {}
                None => others.push(message["rendered"].as_str().unwrap_or(&said).to_owned()),
            }
        }
        Ok((found, others))
    }

    /// Runs the chosen cases of a side: the result of each one, from the file that they write.
    fn execute(
        &self,
        side: Side,
        cases: &[&Case],
        threads: usize,
        files: &RunFiles,
        inputs: &Path,
    ) -> Result<BTreeMap<String, Outcome>> {
        let _ = fs::remove_file(&files.results);
        fs::write(&files.results, b"")?;
        let mut command = self.cargo(side)?;
        command.args(["--", "--exact", &format!("--test-threads={threads}")]);
        command.args(cases.iter().filter_map(|case| case.test.as_ref()));
        command.env("LARAVEL_TEST_RESULTS", &files.results);
        command.env("LARAVEL_TEST_BROWSER_INPUTS", inputs);
        if std::env::var_os("RUST_MIN_STACK").is_none() {
            command.env("RUST_MIN_STACK", (16 << 20).to_string());
        }
        // Its output is of the failures, which the results have too: kept whole for who looks for more.
        let output = fs::File::create(&files.log)?;
        let status = command
            .stdout(output.try_clone()?)
            .stderr(output)
            .status()
            .context("Cannot start cargo")?;
        let mut found = BTreeMap::new();
        for line in fs::read_to_string(&files.results)?.lines() {
            // A line that the end of the process cut is no result.
            let Ok(row) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let (Some(case), Some(status), Some(seconds)) = (
                row["case"].as_str(),
                row["status"].as_str(),
                row["seconds"].as_f64(),
            ) else {
                continue;
            };
            let one = Outcome {
                status: status.to_owned(),
                message: row["message"].as_str().unwrap_or_default().to_owned(),
                seconds,
            };
            ensure!(
                found.insert(case.to_owned(), one).is_none(),
                "{case} gave two results"
            );
        }
        let known: BTreeSet<&str> = cases
            .iter()
            .filter_map(|case| case.test.as_deref())
            .collect();
        ensure!(
            found.keys().all(|case| known.contains(case.as_str())),
            "A case that wasn't chosen ran"
        );
        // The exit of the tests and their results say the same, or something isn't counted.
        let failed = found
            .values()
            .any(|one| matches!(one.status.as_str(), "failed" | "needs_php" | "not_run"));
        if !status.success() || failed || found.len() < known.len() {
            println!(
                "The run against {} ended with {status}: its output is in {}",
                side.application(),
                files.log.display()
            );
        }
        ensure!(
            !(status.success() && failed),
            "The tests ended well with a failed case"
        );
        ensure!(
            status.success() || failed || found.len() < known.len(),
            "The tests against {} ended with {status} and no failed case: see {}",
            side.application(),
            files.log.display()
        );
        Ok(found)
    }
}

const LARAVEL: &str = "version = \"0.7\"";

/// This crate, as the one that it writes names it: the checkout that built the command, or its release.
fn testing_package() -> String {
    let checkout = env!("CARGO_MANIFEST_DIR");
    if Path::new(checkout)
        .join("migration/unit/browser.rs")
        .is_file()
    {
        format!("path = {checkout:?}")
    } else {
        format!("version = \"={}\"", env!("CARGO_PKG_VERSION"))
    }
}

/// A model of the application's crate: the module of `app::models` that has it, and the fields that aren't
/// called as their columns.
struct AppModel {
    name: String,
    module: Vec<String>,
    fields: BTreeMap<String, String>,
    /// The events of its writes that the application hears itself, by the names of Eloquent.
    heard: BTreeSet<&'static str>,
}

/// The module with the models of the application, wherever its crate has them. One may have none yet.
pub(super) fn models_module(krate: &Path, uses: &str) -> Result<String> {
    let library = krate.join("src/lib.rs");
    let public = !library.is_file()
        || fs::read_to_string(library)?
            .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
            .any(|word| word == "models");
    let all = if public {
        "    pub use app::models::*;\n"
    } else {
        ""
    };
    Ok(format!("pub mod models {{\n{all}{uses}}}\n"))
}

/// The models of `src/models` that the crate shows, in its folders too: `models::shop::Order`.
fn app_models(krate: &Path) -> Result<Vec<AppModel>> {
    fn folder(path: &Path, module: &[String], found: &mut Vec<AppModel>) -> Result<()> {
        let own = [path.join("mod.rs"), path.with_extension("rs")]
            .into_iter()
            .find(|file| file.is_file());
        let Some(own) = own else { return Ok(()) };
        let own = fs::read_to_string(own)?;
        let mut entries: Vec<PathBuf> = fs::read_dir(path)?
            .flatten()
            .map(|entry| entry.path())
            .collect();
        entries.sort();
        for entry in entries {
            let Some(name) = entry.file_stem().and_then(|name| name.to_str()) else {
                continue;
            };
            let public = own.lines().any(|line| line == format!("pub mod {name};"));
            let inner: Vec<String> = module.iter().cloned().chain([name.to_owned()]).collect();
            if entry.is_dir() {
                if public {
                    folder(&entry, &inner, found)?;
                }
                continue;
            }
            if name == "mod" || entry.extension().is_none_or(|kind| kind != "rs") {
                continue;
            }
            let shown = own
                .split(&format!("pub use {name}::"))
                .skip(1)
                .filter_map(|rest| rest.split(';').next())
                .collect::<Vec<_>>()
                .join(",");
            let shown: BTreeSet<&str> = shown
                .split(|letter: char| !letter.is_alphanumeric() && letter != '_' && letter != '*')
                .collect();
            for (model, fields) in models_of(&fs::read_to_string(&entry)?) {
                let module = if shown.contains(model.as_str()) || shown.contains("*") {
                    module.to_vec()
                } else if public {
                    inner.clone()
                } else {
                    continue;
                };
                found.push(AppModel {
                    name: model,
                    module,
                    fields,
                    heard: BTreeSet::new(),
                });
            }
        }
        Ok(())
    }
    let mut found = Vec::new();
    let models = krate.join("src/models");
    if models.is_dir() {
        folder(&models, &[], &mut found)?;
        let mut sources = Vec::new();
        rust_sources(&krate.join("src"), &mut sources)?;
        for model in &mut found {
            for source in &sources {
                model.heard.extend(heard(&model.name, source));
            }
        }
    }
    Ok(found)
}

fn rust_sources(folder: &Path, found: &mut Vec<String>) -> Result<()> {
    for entry in fs::read_dir(folder)? {
        let path = entry?.path();
        if path.is_dir() {
            rust_sources(&path, found)?;
        } else if path.extension().is_some_and(|kind| kind == "rs") {
            found.push(fs::read_to_string(&path)?);
        }
    }
    Ok(())
}

/// The events of a model that a file of the application hears: the methods of its `Hooks`, and the listeners of
/// `Created`, `Updated` and `Deleted`.
fn heard(model: &str, source: &str) -> BTreeSet<&'static str> {
    let mut found = BTreeSet::new();
    for hooks in source.split(&format!("impl Hooks for {model} {{")).skip(1) {
        let hooks = hooks.split("\n}").next().unwrap_or_default();
        found.extend(
            ["creating", "updating", "deleting"]
                .into_iter()
                .filter(|event| hooks.contains(&format!("fn {event}("))),
        );
    }
    for (event, name) in [
        ("Created", "created"),
        ("Updated", "updated"),
        ("Deleted", "deleted"),
    ] {
        if source.contains(&format!("{event}<{model}>")) {
            found.insert(name);
        }
    }
    found
}

/// The structs of `#[model]` of a file, with the fields that `#[column("...")]` names.
fn models_of(source: &str) -> Vec<(String, BTreeMap<String, String>)> {
    let mut found = Vec::new();
    let mut lines = source.lines();
    while let Some(line) = lines.next() {
        if !line.starts_with("#[model") {
            continue;
        }
        let Some(name) = lines
            .by_ref()
            .take_while(|line| !line.is_empty())
            .find_map(|line| line.strip_prefix("pub struct "))
        else {
            continue;
        };
        let mut fields = BTreeMap::new();
        let mut column = None;
        for line in lines.by_ref().take_while(|line| *line != "}") {
            let line = line.trim();
            if let Some(name) = line
                .strip_prefix("#[column(\"")
                .and_then(|rest| rest.split('"').next())
            {
                column = Some(name.to_owned());
            } else if let Some((field, _)) = line
                .strip_prefix("pub ")
                .and_then(|rest| rest.split_once(':'))
                && let Some(column) = column.take()
            {
                fields.insert(column, field.to_owned());
            }
        }
        let name = name
            .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
            .next()
            .unwrap_or_default();
        found.push((name.to_owned(), fields));
    }
    found
}

/// typed.rs over the application's own models, and what names those that are in a folder. What PHP does around
/// a row (its events, its setters) the application in Rust does itself, so none of it is a gap here; HEARD says
/// which events its models hear, for the listeners of PHP that have no other one.
fn located(typed: &str, models: &[AppModel]) -> (String, String) {
    let mut out = String::new();
    let mut uses = String::new();
    let mut hears = String::new();
    for block in typed.split_inclusive("\n}\n") {
        let Some(name) = model_name(block) else {
            out.push_str(block);
            continue;
        };
        let class = block
            .split('"')
            .nth(1)
            .unwrap_or_default()
            .replace("\\\\", "\\");
        let folders: Vec<String> = class
            .split('\\')
            .skip_while(|part| *part != "Models")
            .skip(1)
            .map(str::to_lowercase)
            .collect();
        let folders = &folders[..folders.len().saturating_sub(1)];
        let named: Vec<&AppModel> = models.iter().filter(|model| model.name == name).collect();
        let plain = |module: &[String]| -> Vec<String> {
            module.iter().map(|part| part.replace('_', "")).collect()
        };
        let model = named
            .iter()
            .find(|model| plain(&model.module) == folders)
            .or(if let [only] = named.as_slice() {
                Some(only)
            } else {
                None
            });
        if let Some(model) = model.filter(|model| !model.module.is_empty()) {
            let _ = writeln!(
                uses,
                "    pub use app::models::{}::{name};",
                model.module.join("::")
            );
        }
        for event in model.iter().flat_map(|model| &model.heard) {
            let _ = writeln!(hears, "    ({class:?}, {event:?}),");
        }
        for line in block.split_inclusive('\n') {
            let head = line.trim_start();
            if head.starts_with("gap: Some(") {
                out.push_str("    gap: None;\n");
            } else if head.starts_with("events: [") {
                out.push_str("    events: [];\n");
            } else if let Some((field, column)) =
                line.split_once(", //@ the column ")
                    .and_then(|(own, rest)| {
                        let own = own.trim().trim_start_matches("r#");
                        Some((model?.fields.get(own)?, rest))
                    })
            {
                let _ = write!(out, "        {field}, //@ the column {column}");
            } else {
                out.push_str(line);
            }
        }
    }
    let _ = write!(
        out,
        "\n/// The events that the models of the application in Rust hear: model, event.\npub static HEARD: &[(&str, &str)] = &[\n{hears}];\n"
    );
    (out, uses)
}

/// The model of a block of typed.rs.
fn model_name(block: &str) -> Option<&str> {
    block
        .lines()
        .find_map(|line| line.split_once("//@ the model ").map(|(_, name)| name))
}

/// typed.rs without the items that a side lacks: a column goes, a state fails its case with the reason,
/// and a model takes all of its own.
fn without(typed: &str, missing: &BTreeMap<String, String>) -> String {
    if missing.is_empty() {
        return typed.to_owned();
    }
    let mut out = String::new();
    let mut gone = Vec::new();
    for block in typed.split_inclusive("\n}\n") {
        let model = block
            .lines()
            .find_map(|line| line.split_once("//@ ").map(|(_, item)| item))
            .filter(|item| item.starts_with("the model "));
        if let Some(item) = model.filter(|item| missing.contains_key(*item)) {
            let module = block
                .lines()
                .find_map(|line| line.split_once(" in "))
                .map(|(_, rest)| rest.split(';').next().unwrap_or_default().to_owned());
            gone.extend(module);
            let _ = item;
            continue;
        }
        // Without its factory in Rust its rows are made from the one of factories.rs.
        let factory = model_name(block).map(|name| format!("the factory of {name}"));
        let bare = factory
            .filter(|item| missing.contains_key(item))
            .map(|item| {
                block
                    .replacen(
                        "    gap: None;",
                        &format!("    gap: Some(\"the application in Rust lacks {item}\");"),
                        1,
                    )
                    .replacen("    factory: yes;", "    factory: no;", 1)
            });
        let block = bare.as_deref().unwrap_or(block);
        for line in block.split_inclusive('\n') {
            let item = line.trim_end().split_once("//@ ").map(|(_, item)| item);
            match item.and_then(|item| missing.get(item).map(|why| (item, why))) {
                Some((item, _)) if item.starts_with("the column ") => {}
                Some((item, why)) => {
                    let head = line.split_once(" => ").map_or(line, |(head, _)| head);
                    let said = format!("needs PHP (the application in Rust lacks {item}: {why})");
                    let _ = writeln!(
                        out,
                        "{head} => |factory, arguments| {{ return Err(lacks({said:?})) }}, //@ {item}"
                    );
                }
                None => out.push_str(line),
            }
        }
    }
    out.lines()
        .filter(|line| {
            !gone
                .iter()
                .any(|module| line.contains(&format!("&{module}::MODEL")))
        })
        .fold(String::new(), |mut text, line| {
            text.push_str(line);
            text.push('\n');
            text
        })
}

/// The PHP of this command: what it wrote before with another is old.
fn runner_digest(suite: &Suite) -> Result<String> {
    let mut all = String::new();
    for name in [
        "models.php",
        "tenant-tables.php",
        "relation-type.php",
        "models/tables.php",
        "models/deeds.php",
        "models/dates.rs",
        "models/backend.rs",
        "models/fake.rs",
        "runner/browser-app.php",
        "runner/factories.php",
        "runner/browser-schema.php",
    ] {
        all.push_str(&super::digest(&suite.asset(name))?);
    }
    Ok(super::hex(&Sha256::digest(all)[..8]))
}

/// What the models and the facts are read from besides `inputs`: the tests, the languages, and the code that Composer
/// loads from other folders than `app` and `database`. Each file with the digest of its content, one per line.
fn sources(root: &Path) -> Result<String> {
    let json = |name: &str| -> Result<Value> {
        let path = root.join(name);
        if !path.is_file() {
            return Ok(Value::Null);
        }
        super::read_json(&path)
    };
    let mut pending: Vec<PathBuf> = [
        "tests",
        "lang",
        "resources/lang",
        ".env",
        "composer.json",
        "phpunit.xml.dist",
    ]
    .map(PathBuf::from)
    .into();
    fn texts<'v>(value: &'v Value, all: &mut Vec<PathBuf>) {
        let inner: Vec<&'v Value> = match value {
            Value::String(text) => return all.push(PathBuf::from(text)),
            Value::Array(items) => items.iter().collect(),
            Value::Object(items) => items.values().collect(),
            _ => return,
        };
        inner.into_iter().for_each(|value| texts(value, all));
    }
    let composer = json("composer.json")?;
    for section in ["autoload", "autoload-dev"] {
        for kind in ["psr-4", "psr-0", "classmap", "files"] {
            texts(&composer[section][kind], &mut pending);
        }
    }
    // Composer links a package of a folder, whose lock says nothing when its code changes.
    let lock = json("composer.lock")?;
    for section in ["packages", "packages-dev"] {
        for package in lock[section].as_array().into_iter().flatten() {
            if package["dist"]["type"] == "path" {
                texts(&package["dist"]["url"], &mut pending);
            }
        }
    }
    let mut found = BTreeMap::new();
    let mut seen = BTreeSet::new();
    while let Some(path) = pending.pop() {
        let full = root.join(&path);
        if full.is_dir() {
            // The whole project, when Composer loads all of it, has its packages and its caches too.
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            let foreign = ["vendor", "node_modules", "storage"].contains(&name.as_ref())
                || name.starts_with('.');
            if foreign && !path.starts_with("tests") || !seen.insert(full.canonicalize()?) {
                continue;
            }
            for entry in fs::read_dir(&full)? {
                let inner = path.join(entry?.file_name());
                if root.join(&inner).is_dir()
                    || inner
                        .extension()
                        .is_some_and(|kind| kind == "php" || kind == "json")
                {
                    pending.push(inner);
                }
            }
        } else if full.is_file() {
            let name = super::lexical(&path).to_string_lossy().into_owned();
            found.insert(name, super::digest(&full)?);
        }
    }
    Ok(found
        .iter()
        .map(|(path, digest)| format!("{digest} {path}\n"))
        .collect())
}

/// The files that two lists of [`sources`] don't have alike.
fn other_sources<'a>(before: &'a str, now: &'a str) -> Vec<&'a str> {
    let lines = |text: &'a str| text.lines().collect::<BTreeSet<_>>();
    let paths: BTreeSet<&str> = lines(before)
        .symmetric_difference(&lines(now))
        .filter_map(|line| line.split_once(' '))
        .map(|(_, path)| path)
        .collect();
    paths.into_iter().collect()
}

fn write_if_changed(path: &Path, content: &[u8]) -> Result<()> {
    rust::write_if_changed(path, content)
}

/// The browser test files of a folder, which phpunit.xml keeps apart from those of `suite test`.
fn test_files(root: &Path, path: &str, found: &mut Vec<String>) {
    if root.join(path).is_dir() {
        for entry in fs::read_dir(root.join(path))
            .into_iter()
            .flatten()
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().into_owned();
            if entry.path().is_dir() || name.ends_with("Test.php") {
                test_files(
                    root,
                    &format!("{}/{name}", path.trim_end_matches('/')),
                    found,
                );
            }
        }
    } else if root.join(path).is_file() {
        found.push(path.to_owned());
    }
}

fn remove_file(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Cannot remove {}", path.display())),
    }
}

fn remove_dir(path: &Path) -> Result<()> {
    match fs::remove_dir_all(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error).with_context(|| format!("Cannot remove {}", path.display())),
    }
}

/// Publish generated files by renaming from a staging folder. Keep the dates of unchanged files,
/// and use a hard link if the other event variant already has identical bytes. The digest of the
/// Rust sources updates a crate entry point even when the file it now links to has an older date.
fn sync_generated(from: &Path, to: &Path, other: &Path) -> Result<String> {
    fs::create_dir_all(to)?;
    let mut revision = Sha256::new();
    let mut names = BTreeSet::new();
    let mut entries = fs::read_dir(from)?.collect::<std::io::Result<Vec<_>>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = entry.file_name();
        let (source, target, sibling) = (entry.path(), to.join(&name), other.join(&name));
        if entry.file_type()?.is_dir() {
            revision.update(name.as_encoded_bytes());
            revision.update([0]);
            revision.update(sync_generated(&source, &target, &sibling)?);
        } else {
            let contents = fs::read(&source)?;
            if source
                .extension()
                .is_some_and(|extension| extension == "rs")
            {
                revision.update(name.as_encoded_bytes());
                revision.update([0]);
                revision.update((contents.len() as u64).to_le_bytes());
                revision.update(&contents);
            }
            if !fs::read(&target).is_ok_and(|known| known == contents) {
                let link = source.with_extension("suite-link");
                if fs::read(&sibling).is_ok_and(|known| known == contents)
                    && fs::hard_link(&sibling, &link).is_ok()
                {
                    fs::rename(link, target)?;
                } else {
                    fs::rename(source, target)?;
                }
            }
        }
        names.insert(name);
    }
    for entry in fs::read_dir(to)? {
        let entry = entry?;
        if !names.contains(&entry.file_name()) && entry.file_name() != "lib.rs" {
            if entry.file_type()?.is_dir() {
                remove_dir(&entry.path())?;
            } else {
                remove_file(&entry.path())?;
            }
        }
    }
    Ok(super::hex(&revision.finalize()[..16]))
}

/// The translations of tests that are gone.
fn remove_others(root: &Path, folder: &Path, written: &BTreeSet<&str>) -> Result<()> {
    for entry in fs::read_dir(folder)?.flatten() {
        let path = entry.path();
        if path.is_dir() {
            remove_others(root, &path, written)?;
        } else if folder != root {
            let name = path.strip_prefix(root)?.to_string_lossy().into_owned();
            if !written.contains(name.as_str()) {
                fs::remove_file(&path)?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outcome(status: &str) -> Outcome {
        Outcome {
            status: status.into(),
            message: format!("said {status}"),
            seconds: 1.0,
        }
    }

    #[test]
    fn the_hooks_and_the_listeners_of_a_model_are_its_own() {
        let source = "impl Hooks for Order {\n    async fn creating(draft: &mut Draft<Self>) -> Result<()> {\n    }\n}\n\nimpl Hooks for OrderLine {\n    async fn updating(&mut self) -> Result<()> {\n    }\n}\n\n#[listener]\nasync fn told(event: Event<Deleted<Order>>) {}\n";
        assert_eq!(heard("Order", source), ["creating", "deleted"].into());
        assert_eq!(heard("OrderLine", source), ["updating"].into());
        assert_eq!(heard("Line", source), BTreeSet::new());
    }

    #[test]
    fn a_browser_case_name_is_exact_and_unique() {
        let case = |file: &str, name: &str| Case {
            file: file.into(),
            name: name.into(),
            test: None,
            reason: None,
            kind: Kind::Review,
            engine: String::new(),
        };
        let cases = [
            case("OrdersTest.php", "it checks an order"),
            case("OrdersTest.php", "it checks an order with (closed)"),
            case("StockTest.php", "it checks an order"),
        ];
        assert_eq!(select_case(&cases, None).unwrap().len(), 3);
        let selected = select_case(&cases, Some("it checks an order with (closed)")).unwrap();
        assert_eq!(selected.len(), 1);
        assert!(std::ptr::eq(&selected[0], &cases[1]));
        assert!(select_case(&cases, Some("checks an order")).is_err());
        assert!(select_case(&cases, Some("it checks an order")).is_err());
    }

    #[test]
    fn only_two_passes_are_a_pass() {
        let of = |php: Option<&str>, rust: Option<&str>| {
            compared(php.map(outcome).as_ref(), rust.map(outcome).as_ref()).0
        };
        assert_eq!(of(Some("passed"), Some("passed")), PASSES);
        assert_eq!(of(Some("failed"), Some("failed")), FAILS);
        assert_eq!(of(Some("passed"), Some("not_run")), LOST);
        assert_eq!(of(Some("not_run"), Some("failed")), LOST);
        assert_eq!(of(Some("passed"), Some("failed")), ONLY_PHP);
        assert_eq!(of(Some("failed"), Some("passed")), ONLY_RUST);
        for (php, rust) in [(None, Some("passed")), (Some("passed"), None), (None, None)] {
            assert_eq!(of(php, rust), LOST);
        }
        for other in ["skipped", "needs_php"] {
            assert_eq!(of(Some(other), Some("passed")), CANNOT);
            assert_eq!(of(Some("passed"), Some(other)), CANNOT);
            assert_eq!(of(Some("failed"), Some(other)), CANNOT);
        }
    }

    #[test]
    fn what_a_side_lacks_leaves_the_rest() {
        let typed = "typed_model! {\n    \"App\\\\A\" => A in a_model; //@ the model A\n    columns: [\n        id, //@ the column id of A\n        name, //@ the column name of A\n    ];\n    states: [\n        \"old\" => |factory, arguments| { factory.old() }, //@ the state old of AFactory\n    ];\n}\ntyped_model! {\n    \"App\\\\B\" => B in b_model; //@ the model B\n}\n\npub static MODELS: &[&TypedModel] = &[\n    &a_model::MODEL,\n    &b_model::MODEL\n];\n";
        let missing = |items: &[&str]| {
            items
                .iter()
                .map(|item| ((*item).to_owned(), "gone".to_owned()))
                .collect::<BTreeMap<_, _>>()
        };
        assert_eq!(without(typed, &missing(&[])), typed);
        let column = without(typed, &missing(&["the column name of A"]));
        assert!(
            !column.contains("name,") && column.contains("id,"),
            "{column}"
        );
        let state = without(typed, &missing(&["the state old of AFactory"]));
        assert!(state.contains("\"old\" => |factory, arguments| { return Err(lacks(\"needs PHP (the application in Rust lacks the state old of AFactory: gone)\")) },"), "{state}");
        let model = without(typed, &missing(&["the model B"]));
        assert!(
            !model.contains("b_model") && model.contains("&a_model::MODEL"),
            "{model}"
        );
    }

    #[test]
    fn a_change_of_the_application_is_found() {
        let root = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = root.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("app/Models/Task.php", "one");
        write("database/factories/TaskFactory.php", "one");
        let record = root.path().join("record");
        assert!(inputs::changed(root.path(), &record).is_some());
        let keep = || fs::write(&record, inputs::state(root.path())).unwrap();
        keep();
        assert_eq!(inputs::changed(root.path(), &record), None);
        for name in [
            "app/Models/Task.php",
            "app/Observers/TaskObserver.php",
            "app/Casts/Money.php",
            "app/Enums/Status.php",
            "database/factories/TaskFactory.php",
            "database/migrations/2026_01_01_tasks.php",
        ] {
            write(name, "two");
            assert_eq!(inputs::changed(root.path(), &record).as_deref(), Some(name));
            keep();
        }
        fs::remove_file(root.path().join("app/Casts/Money.php")).unwrap();
        assert_eq!(
            inputs::changed(root.path(), &record).as_deref(),
            Some("app/Casts/Money.php")
        );
    }
}
