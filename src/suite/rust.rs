//! `suite rust`: the translated tests of `[rust] tests`, run against the application in Rust.
//!
//! The test files stay the ones that PHP runs. This writes a Cargo workspace in
//! `.laravel-test/rust/` and runs it with `cargo test`:
//!
//! - `evaluator/`: the runtime, `backend.rs` (which answers the steps with the application in Rust), the
//!   factories generated from the PHP ones and the project's Rust helpers.
//! - `relay/`: what is between the cases and PostgreSQL, compiled once.
//! - `files/`: the test files, a few in each crate, so that a change of one compiles only those.
//! - `tests/suite.rs`: the cases of the selected files, and the tables of `facts.rs`.
use super::{Suite, workers};
use crate::process::Start;
use crate::source;
use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::Deserialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::{self, File, TryLockError};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Backend {
    /// The application in Rust: its crate, relative to the configuration. Its library is `app`.
    #[serde(rename = "crate")]
    pub(super) krate: PathBuf,
    /// The function that returns its test application's builder.
    #[serde(default = "application")]
    pub(super) application: String,
    /// Rust versions of the PHP test helpers that the cases call: a file with
    /// `pub fn helpers() -> Vec<(&'static str, rust_backend::Helper)>`.
    /// Of a PHP class whose work the application in Rust does: `Class->method`, whose first argument is the object,
    /// `Class::method` for a static one, and `Class::__construct` and `Class::resolve` (the one of the container) for
    /// an object that needs more than its arguments.
    pub(super) helpers: Option<PathBuf>,
    /// The test files and folders whose cases run against it.
    pub(super) tests: Vec<String>,
    /// Folders and files of the application in PHP, such as `app/Support/Fabrication`, whose classes only make the data of
    /// tests and seeders: the cases run their PHP in Rust, as that of the factories. Never the classes under test.
    #[serde(default)]
    pub(super) data: Vec<String>,
    /// Only the cases whose Rust test name (`InvoiceSearchTest__it_finds_…`) contains one of these.
    #[serde(default)]
    cases: Vec<String>,
    /// The cases that say nothing of the application in Rust, such as those that read the PHP source.
    #[serde(default)]
    not_applicable: Vec<NotApplicable>,
    /// The test files in the crate: those with a case to run, or every file of `tests`.
    #[serde(default)]
    compile: Compile,
    /// The environment of its test application, such as DATABASE_URL.
    #[serde(default)]
    pub(super) env: BTreeMap<String, String>,
    /// The schema of its test database as SQL. By default, `pg_dump --schema-only` of the suite's
    /// PHP test database without Laravel's `migrations` table, with the connection of the
    /// application's .env.testing or .env. A file is loaded as it is.
    pub(super) schema: Option<PathBuf>,
    /// The rows that the PHP test case finds in its database before the first case, as SQL: what
    /// its preparation seeds.
    rows: Option<PathBuf>,
    /// The crates that its helpers use beside those of the generated one, as Cargo.toml has them.
    #[serde(default)]
    dependencies: BTreeMap<String, toml::Value>,
}

/// Cases that don't apply to the application in Rust: they neither run nor pass there, and are counted apart. In PHP
/// they run as the others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NotApplicable {
    /// A test file, a folder of them or a glob.
    tests: String,
    /// Only the test with this PHP name, with all its data sets.
    name: Option<String>,
    reason: String,
}

impl std::fmt::Display for NotApplicable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.tests)?;
        self.name
            .iter()
            .try_for_each(|name| write!(f, " ({name:?})"))
    }
}

/// An entry of `not_applicable` and its test files.
struct Apart<'a> {
    entry: &'a NotApplicable,
    files: BTreeSet<&'a str>,
}

impl Apart<'_> {
    fn has(&self, path: &str, name: &str) -> bool {
        self.files.contains(path)
            && self
                .entry
                .name
                .as_ref()
                .is_none_or(|test| source::excluded_case(name, std::slice::from_ref(test)))
    }
}

/// The files of each entry, among those of `[rust] tests`. One without a reason or without a file is an error.
fn apart<'a>(entries: &'a [NotApplicable], files: &'a BTreeSet<String>) -> Result<Vec<Apart<'a>>> {
    entries
        .iter()
        .map(|entry| {
            ensure!(
                !entry.reason.trim().is_empty(),
                "[[rust.not_applicable]] {entry}: say the reason"
            );
            let glob = globset::Glob::new(&entry.tests)
                .context("[[rust.not_applicable]] tests")?
                .compile_matcher();
            let folder = [entry.tests.trim_end_matches('/').to_owned()];
            let files: BTreeSet<&str> = files
                .iter()
                .map(String::as_str)
                .filter(|path| source::selected(&folder, path) || glob.is_match(path))
                .collect();
            ensure!(
                !files.is_empty(),
                "[[rust.not_applicable]] {entry} matches no test file of [rust] tests"
            );
            Ok(Apart { entry, files })
        })
        .collect()
}

/// `selected` builds in a fraction of the time and disk when few cases of a large suite run.
/// `all` does not build again for another choice of files, and a run with a case to run compiles
/// every translated file.
#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Compile {
    #[default]
    Selected,
    All,
}

/// The cases of a test file in the crate.
struct FileCases<'a> {
    path: &'a str,
    /// The translated function, the PHP name and the Rust test name of each.
    cases: Vec<(&'a str, &'a str, String)>,
    /// The Rust test names of those to run.
    chosen: Vec<String>,
    /// Of those that would run, the ones that don't apply: the entry of each.
    apart: Vec<usize>,
}

impl FileCases<'_> {
    fn compiled(&self, compile: Compile) -> bool {
        compile == Compile::All && !self.cases.is_empty() || !self.chosen.is_empty()
    }
}

/// The generated crate's library: the migrations, which only a new schema recompiles.
const LIB: &str = "//! Written by `cargo laravel-test suite rust`: the test database's migrations. laravel-rust rebuilds\n//! its test databases when the crate that registers them recompiles, so they live apart from the\n//! tests, which change on each translation.\nlaravel::db::migrations!(pub fn schema = \"migrations\");\n";

/// The connections that the application in Rust has a schema dump for, in `database/schema`.
fn dumped(krate: &Path) -> Vec<String> {
    let mut found: Vec<String> = fs::read_dir(krate.join("database/schema"))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| {
            let name = entry.file_name().to_string_lossy().into_owned();
            name.strip_suffix("-schema.sql")
                .or_else(|| name.strip_suffix("-schema.dump"))
                .map(str::to_owned)
        })
        .collect();
    found.sort();
    found.dedup();
    found
}

/// Write the library of the test database. laravel-rust loads the application's own dump of a
/// connection before the migrations, and the tables of schema.sql would then be there twice: a
/// dump that makes nothing goes in its place.
pub(super) fn write_library(home: &Path, krate: &Path) -> Result<()> {
    let dumps = dumped(krate);
    let mut library = LIB.to_owned();
    if !dumps.is_empty() {
        library.push_str("\n/// In place of the application's own schema dumps: schema.sql makes the tables.\npub fn dumps() -> laravel::db::SchemaDumps {\n    laravel::db::schema!(\"dumps\")\n}\n");
    }
    for connection in dumps {
        write_if_changed(
            &home.join(format!("dumps/{connection}-schema.sql")),
            b"SELECT 1;\n",
        )?;
    }
    write_if_changed(&home.join("src/lib.rs"), library.as_bytes())
}

/// The migration that loads schema.sql, which is in `home`.
pub(super) fn write_migration(suite: &Suite, home: &Path) -> Result<()> {
    let mut migration = fs::read_to_string(suite.asset("unit/load_schema.rs"))?;
    migration.push_str("\nconst SCHEMA: &str = include_str!(\"../schema.sql\");\n");
    write_if_changed(
        &home.join("migrations/2000_01_01_000000_load_schema.rs"),
        migration.as_bytes(),
    )
}

/// The call that gives the application the dumps of [`write_library`], when it wrote any.
pub(super) fn with_dumps(krate: &Path, library: &str) -> String {
    if dumped(krate).is_empty() {
        String::new()
    } else {
        format!("\n        .with_schema({library}::dumps())")
    }
}

/// The evaluator's build script. The other crates have none of these: what they use of it is compiled there.
const BUILD: &str = r#"fn main() {
    println!("cargo:rustc-cfg=rust_backend");
    println!("cargo:rustc-cfg=rust_data");
    // The macros of the runtime are those of the crates of the tests.
    println!("cargo:rustc-cfg=unit_runtime");
    println!("cargo:rustc-cfg=relay_crate");
    for name in ["rust_backend", "rust_data", "php_application", "relay_crate", "rust_events", "unit_runtime"] {
        println!("cargo::rustc-check-cfg=cfg({name})");
    }
    println!("cargo::rerun-if-changed=build.rs");
}
"#;

/// What the cases run besides the PHP application: the application in Rust, its helpers and its
/// schema. The PHP path's impact map does not know them, so TIA runs every case when one changes.
pub(super) fn inputs(suite: &Suite) -> Vec<PathBuf> {
    let Some(backend) = suite.config.rust.as_ref() else {
        return Vec::new();
    };
    let mut paths = vec![suite.resolve(&backend.krate)];
    paths.extend(backend.helpers.iter().map(|path| suite.resolve(path)));
    paths.extend(
        backend
            .schema
            .iter()
            .chain(&backend.rows)
            .map(|path| suite.resolve(path)),
    );
    paths
}

pub(super) fn application() -> String {
    "app::testing::configure".into()
}

/// One run of `suite rust`, or of `suite browser`, of a project at a time: they share the crate,
/// whose tests depend on the files chosen, and the binary that cargo builds from it. Take it before
/// reading what to translate or run, and keep it until the tests end.
pub(super) fn lock(suite: &Suite, phase: &str) -> Result<File> {
    let home = suite.base.join(".laravel-test").join(phase);
    fs::create_dir_all(&home)?;
    // All of it is written again, and some has values of the application's configuration.
    write_if_changed(&home.join(".gitignore"), b"*\n")?;
    let lock = File::create(home.join("run.lock"))?;
    if let Err(error) = lock.try_lock() {
        if let TryLockError::WouldBlock = error {
            println!("Waiting for another `suite {phase}` of this project to finish.");
        }
        lock.lock()
            .with_context(|| format!("Cannot lock .laravel-test/{phase}"))?;
    }
    Ok(lock)
}

/// The files in PHP that every test may use, in the order that they load: Pest.php and `[translate] helpers`.
fn shared_files(suite: &Suite) -> Result<Vec<PathBuf>> {
    let mut found = vec![suite.root.join("tests/Pest.php")];
    for pattern in &suite.config.translate.helpers {
        let mut files;
        if pattern.contains(['*', '[', '?', '{']) {
            let glob = globset::GlobBuilder::new(pattern)
                .literal_separator(true)
                .build()?
                .compile_matcher();
            // The folder before the first mark.
            let plain = pattern
                .split(['*', '[', '?', '{'])
                .next()
                .unwrap_or_default();
            let folder = suite
                .root
                .join(plain.rsplit_once('/').map_or("", |(folder, _)| folder));
            files = super::check::under(&folder, "php");
            files.retain(|file| {
                file.strip_prefix(&suite.root)
                    .is_ok_and(|path| glob.is_match(path))
            });
        } else {
            files = vec![suite.root.join(pattern)];
        }
        for file in files {
            if file.is_file() && !found.contains(&file) {
                found.push(file);
            }
        }
    }
    Ok(found)
}

/// `suite rust --check`: which of the cases have no step that needs PHP, read from their steps. It runs none and
/// compiles nothing.
pub(super) fn check(
    suite: &Suite,
    only: &[String],
    assumed: &[String],
    report: Option<&Path>,
    jobs: usize,
) -> Result<()> {
    let backend = suite.backend()?;
    let targets = suite.select(&backend.tests)?;
    let _lock = lock(suite, "rust")?;
    let mut all: BTreeSet<String> = suite.test_files(&[])?.into_iter().collect();
    all.extend(source::read_manifest(&suite.tests)?.into_keys());
    all.retain(|path| source::selected(&targets, path));
    let apart = apart(&backend.not_applicable, &all)?;
    // The tests of [rust] tests that changed are translated again, as `suite test` does.
    let mut selected = suite.test_files(only)?;
    selected.retain(|path| source::selected(&targets, path));
    super::prepare(suite, jobs, &selected)?;
    suite.check_enums()?;
    let manifest = source::read_manifest(&suite.tests)?;
    let files: Vec<(&String, &serde_json::Value)> = manifest
        .iter()
        .filter(|(path, row)| {
            source::selected(&targets, path)
                && row["cases"]
                    .as_array()
                    .is_some_and(|cases| !cases.is_empty())
        })
        .collect();
    let excluded = suite.excluded()?;
    check_apart(&apart, &files, &excluded, only)?;
    let plan = plan(&files, &excluded, &apart, only, &backend.cases)?;
    let (_, left_out) = not_applicable(&apart, &plan);
    let mut cases = Vec::new();
    for file in &plan {
        let chosen: std::collections::HashSet<&String> = file.chosen.iter().collect();
        let of_file = file.cases.iter().filter(|(.., test)| chosen.contains(test));
        let of_file: Vec<_> = of_file
            .map(|(function, name, test)| super::check::Case {
                function: (*function).to_owned(),
                name: (*name).to_owned(),
                test: test.clone(),
            })
            .collect();
        if !of_file.is_empty() {
            cases.push((file.path.to_owned(), of_file));
        }
    }
    ensure!(
        !cases.is_empty(),
        "No translated test of [rust] tests is selected"
    );
    let krate = suite
        .resolve(&backend.krate)
        .canonicalize()
        .context("The [rust] crate does not exist")?;
    let home = suite.base.join(".laravel-test/rust");
    fs::create_dir_all(&home)?;
    super::browser::Project::of_rust(suite, backend, &home)?.write_facts(&home)?;
    let read = |name: &str| fs::read_to_string(suite.asset(&format!("unit/{name}")));
    let mut evaluator = Vec::new();
    for name in super::browser::EVALUATOR
        .iter()
        .chain(&["backend.rs", "language.rs"])
    {
        evaluator.push((name.trim_end_matches(".rs").to_owned(), read(name)?));
    }
    let checked = super::check::check(&super::check::Input {
        root: suite.root.clone(),
        tests: suite.tests.clone(),
        helpers: backend.helpers.as_ref().map(|path| suite.resolve(path)),
        assumed: assumed.to_vec(),
        jobs: super::jobs::table(suite, Some(&krate))?,
        packages: packages(&krate),
        krate,
        facts: home.clone(),
        evaluator,
        natives: vec![read("testing.rs")?, read("runtime.rs")?],
        translation: read("project-methods.php")?,
        compiler: fs::read_to_string(suite.asset("compiler.php"))?,
        bases: bases(suite),
        shared: shared_files(suite)?,
        cases,
    })?;
    let rows = report.map_or_else(|| home.join("check.jsonl"), Path::to_path_buf);
    fs::write(&rows, super::check::rows(&checked))
        .with_context(|| format!("write {}", rows.display()))?;
    println!(
        "{}\n{left_out}Each case with all its reasons: {}",
        super::check::report(&checked, 40),
        rows.display()
    );
    Ok(())
}

/// Where the source is of the packages of the application in Rust that are made with laravel-rust, or are it: they bring
/// commands of their own. None when Cargo doesn't say, as without network the first time.
fn packages(krate: &Path) -> Vec<PathBuf> {
    let found = Command::new("cargo")
        .args(["metadata", "--format-version", "1", "--offline"])
        .arg("--manifest-path")
        .arg(krate.join("Cargo.toml"))
        .answer_with(Stdio::null());
    let known: serde_json::Value = found
        .ok()
        .and_then(|found| serde_json::from_slice(&found.stdout).ok())
        .unwrap_or_default();
    let own = krate.join("Cargo.toml");
    let of_laravel = |name: &serde_json::Value| {
        name.as_str()
            .is_some_and(|name| name.starts_with("laravel"))
    };
    let packages = known["packages"].as_array().into_iter().flatten();
    packages
        .filter(|package| {
            let mut asks = package["dependencies"].as_array().into_iter().flatten();
            of_laravel(&package["name"]) || asks.any(|of| of_laravel(&of["name"]))
        })
        .filter_map(|package| package["manifest_path"].as_str().map(PathBuf::from))
        .filter(|manifest| *manifest != own)
        .filter_map(|manifest| Some(manifest.parent()?.join("src")))
        .collect()
}

/// How long the phases of a run took.
#[derive(Default)]
struct Times {
    waited: Duration,
    /// Translating the tests, and reading the application in PHP meanwhile.
    prepared: Duration,
    translated: Duration,
    read: Duration,
    written: Duration,
    compiled: Duration,
    ran: Duration,
}

impl std::fmt::Display for Times {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let seconds = |time: Duration| format!("{:.1} s", time.as_secs_f64());
        let all = self.waited + self.prepared + self.written + self.compiled + self.ran;
        write!(f, "Times: {}", seconds(all))?;
        if self.waited > Duration::from_millis(50) {
            write!(f, ", {} waiting for another run", seconds(self.waited))?;
        }
        write!(
            f,
            ", {} preparing (tests {}, models {}), {} writing the crates, {} compiling, {} running the cases",
            seconds(self.prepared),
            seconds(self.translated),
            seconds(self.read),
            seconds(self.written),
            seconds(self.compiled),
            seconds(self.ran)
        )
    }
}

/// The time since `from`, which begins again now.
fn lap(from: &mut Instant) -> Duration {
    let now = Instant::now();
    now - std::mem::replace(from, now)
}

pub(super) fn run(
    suite: &Suite,
    only: &[String],
    threads: Option<usize>,
    jobs: usize,
) -> Result<bool> {
    let backend = suite.backend()?;
    let targets = suite.select(&backend.tests)?;
    let mut times = Times::default();
    let mut clock = Instant::now();
    let _lock = lock(suite, "rust")?;
    times.waited = lap(&mut clock);
    let home = suite.base.join(".laravel-test/rust");
    let mut all: BTreeSet<String> = suite.test_files(&[])?.into_iter().collect();
    all.extend(source::read_manifest(&suite.tests)?.into_keys());
    all.retain(|path| source::selected(&targets, path));
    let apart = apart(&backend.not_applicable, &all)?;
    // The tests of [rust] tests that changed are translated again, as `suite test` does.
    let mut selected = suite.test_files(only)?;
    selected.retain(|path| source::selected(&targets, path));
    // The models of the application in PHP, its factories and what else a step may ask of it. Neither needs the other.
    let project = std::thread::scope(|scope| {
        let models = scope.spawn(|| {
            let started = Instant::now();
            let project = super::browser::Project::of_rust(suite, backend, &home);
            (project, started.elapsed())
        });
        let translated = super::prepare(suite, jobs, &selected);
        times.translated = clock.elapsed();
        let (project, read) = models
            .join()
            .map_err(|_| anyhow!("The thread of the models panicked"))?;
        times.read = read;
        translated.and(project)
    })?;
    suite.check_enums()?;
    times.prepared = lap(&mut clock);
    let manifest = source::read_manifest(&suite.tests)?;
    let files: Vec<(&String, &serde_json::Value)> = manifest
        .iter()
        .filter(|(path, row)| {
            source::selected(&targets, path)
                && row["cases"].as_array().is_some_and(|c| !c.is_empty())
        })
        .collect();
    ensure!(
        files.iter().any(|(path, _)| source::selected(only, path)),
        "No translated test of [rust] tests is selected"
    );
    // A test deleted after its translation keeps its row: the PHP path refuses it too.
    for (path, _) in &files {
        ensure!(
            suite.root.join(path.as_str()).is_file(),
            "Missing test {path}: translate the suite again"
        );
    }
    // The cases of the groups phpunit.xml leaves out, which the PHP path drops too.
    let excluded = suite.excluded()?;
    let krate = suite
        .resolve(&backend.krate)
        .canonicalize()
        .context("The [rust] crate does not exist")?;
    check_apart(&apart, &files, &excluded, only)?;
    let plan = plan(&files, &excluded, &apart, only, &backend.cases)?;
    let (left_out, reasons) = not_applicable(&apart, &plan);
    let chosen: Vec<&String> = plan.iter().flat_map(|file| &file.chosen).collect();
    let cases: usize = plan.iter().map(|file| file.cases.len()).sum();
    if chosen.is_empty() {
        println!(
            "Rust backend: 0 of {cases} cases, of {} files{left_out}; no {}case of these files is in [rust] cases, nothing to run",
            plan.len(),
            if left_out.is_empty() { "" } else { "other " }
        );
        print!("{reasons}");
        return Ok(true);
    }
    println!(
        "Rust backend: {} of {cases} cases{left_out}, compiling {} of {} files, against {}",
        chosen.len(),
        plan.iter()
            .filter(|file| file.compiled(backend.compile))
            .count(),
        plan.len(),
        krate.display()
    );
    fs::create_dir_all(home.join("migrations"))?;
    fs::create_dir_all(home.join("tests"))?;

    // The runtime, as each batch has it, and the backend that answers its steps.
    for name in [
        "runtime.rs",
        "testing.rs",
        "language.rs",
        "spreadsheets.rs",
        "word.rs",
        "images.rs",
        "workbooks.rs",
        "pdfs.rs",
        "validators.rs",
        "xml.rs",
        "generators.rs",
        "openssl.rs",
    ] {
        write_if_changed(
            &home.join(name),
            &fs::read(suite.asset(&format!("unit/{name}")))?,
        )?;
    }
    write_if_changed(&home.join("backend.rs"), &evaluator(suite, Some(&krate))?)?;
    let models = project.write_facts(&home)?;
    write_signatures(suite, &home)?;
    let schema = match &backend.schema {
        Some(path) => fs::read(suite.resolve(path))?,
        None => dump_schema(suite)?,
    };
    let schema = match &backend.rows {
        Some(path) => [schema, fs::read(suite.resolve(path))?].join(&b"\n"[..]),
        None => schema,
    };
    write_if_changed(&home.join("schema.sql"), &schema)?;
    write_migration(suite, &home)?;

    // laravel-rust rebuilds its test databases whenever the crate that calls `migrations!`
    // recompiles: in a library of their own, they outlive a new translation of the tests.
    write_library(&home, &krate)?;

    let (package, laravel) = app_package(&krate)?;
    super::jobs::write_crate(
        suite,
        &krate,
        &home,
        &format!(
            "app = {{ package = {package:?}, path = {:?} }}\nlaravel = {{ package = \"laravel-rust\", {laravel}, default-features = false }}\n",
            krate.display().to_string()
        ),
    )?;
    let app = format!(
        "{{ package = {package:?}, path = {:?} }}",
        krate.display().to_string()
    );
    let laravel = format!("{{ package = \"laravel-rust\", {laravel}, default-features = false }}");
    write_evaluator_manifest(&home, backend, &app, &laravel)?;
    write_relay(&home)?;
    // The application's versions of the crates they share, again whenever its lockfile changes.
    if krate.join("Cargo.lock").is_file() {
        let digest = super::digest(&krate.join("Cargo.lock"))?;
        let mark = home.join("app-lock.sha256");
        if !home.join("Cargo.lock").is_file()
            || fs::read_to_string(&mark).ok().as_deref() != Some(digest.as_str())
        {
            fs::copy(krate.join("Cargo.lock"), home.join("Cargo.lock"))?;
            fs::write(&mark, &digest)?;
        }
    }

    let mut evaluator = format!(
        "// Written by `cargo laravel-test suite rust`: what answers the steps of the translated tests.\n{ATTRIBUTES}include!(\"../../runtime.rs\");\ninclude!(\"../../testing.rs\");\ninclude!(\"../../backend.rs\");\ninclude!(\"../factories.rs\");\ninclude!(\"../signatures.rs\");\npub use laravel_test_jobs as app_jobs;\ninclude!(\"../../cases.rs\");\n#[path = \"../app.rs\"]\npub mod app_facts;\n"
    );
    evaluator.push_str(&super::browser::models_module(&krate, &models)?);
    // The helpers file may also have `configure`, which sets a key of config([...]).
    let mut configure = "None";
    let helpers = backend
        .helpers
        .as_ref()
        .map(|path| suite.resolve(path).canonicalize())
        .transpose()
        .context("The [rust] helpers file does not exist")?;
    if let Some(path) = &helpers
        && fs::read_to_string(path)?.contains("pub fn configure(")
    {
        configure = "Some(helpers::configure)";
    }
    evaluator.push_str(&helpers_module(helpers.as_deref()));
    let enums = suite.tests.join(source::ENUMS);
    let enums = if enums.is_file() {
        fs::read_to_string(enums)?
    } else {
        String::new()
    };
    writeln!(evaluator, "pub mod enums {{\nuse super::*;\n{enums}\n}}")?;
    let tests = test_crates(&suite.tests, &plan, backend.compile, &bases(suite))?;
    let mut facts = String::new();
    evaluator.push_str(&linked(&tests.functions, "tests", &mut facts)?);
    write_if_changed(&home.join("evaluator/src/lib.rs"), evaluator.as_bytes())?;
    let factories = fs::read_to_string(home.join("factories.rs"))?;
    let declarations = linked_factories(&factories, &mut facts)?;
    write_if_changed(
        &home.join("evaluator/factories.rs"),
        declarations.as_bytes(),
    )?;
    for name in ["app", "signatures"] {
        let whole = fs::read_to_string(home.join(format!("{name}.rs")))?;
        let types = linked(&whole, name, &mut facts)?;
        write_if_changed(&home.join(format!("evaluator/{name}.rs")), types.as_bytes())?;
    }
    write_if_changed(&home.join("facts.rs"), facts.as_bytes())?;
    write_test_crates(&home, &plan, &tests.crates)?;
    write_if_changed(
        &home.join("Cargo.toml"),
        workspace_manifest(backend, &tests.crates, &app, &laravel).as_bytes(),
    )?;
    let mut rust = format!(
        "// Written by `cargo laravel-test suite rust`: the translated tests, against the application in Rust.\n{ATTRIBUTES}use laravel_test_evaluator::*;\nuse laravel_test_rust_backend::schema;\nmod facts {{\n    include!(\"../facts.rs\");\n}}\n\n"
    );
    let mut env = backend.env.clone();
    if !env.contains_key("DATABASE_URL") {
        // A database of its own beside the PHP one, on the same server.
        let database = format!("{}_rust", suite.config.database);
        env.insert(
            "DATABASE_URL".into(),
            database_url(&php_env(suite), "pgsql", &database),
        );
    }
    // The `array` drivers of PHP, by the name that laravel-rust has for them.
    let php = php_env(suite);
    for (name, own) in super::browser::OWN_STORES {
        if !env.contains_key(name) && php.get(name).is_some_and(|v| v == "array") {
            env.insert(name.into(), own.into());
        }
    }
    // What the test encrypts, the application reads.
    if let Some(key) = php_test_value(suite, "APP_KEY").filter(|key| !key.is_empty()) {
        env.entry("APP_KEY".into()).or_insert(key);
    }
    let mut envs = String::new();
    for (name, value) in &env {
        write!(envs, "({name:?}, {value:?}), ")?;
    }
    writeln!(
        rust,
        "pub fn application(overrides: &[(String, Value)]) -> laravel::Application {{\n    let overrides = overrides.to_vec();\n    let environment = rust_backend::environment::over(rust_backend::relayed(&[{envs}]), &overrides);\n    let application = {}()\n        .with_migrations(schema()){};\n    // Another application that goes on with a case has the database as the case left it.\n    let application = if rust_backend::settings::goes_on() {{ application }} else {{ application.refresh_database() }};\n    application\n        .with_envs(environment)\n        .with_config(move |config, _| rust_backend::configure(config, &overrides, {configure}))\n        .with_middleware(|middleware, _| {{\n            middleware.prepend(browser_data::front());\n        }})\n        .with_services(rust_backend::doubles::queue::register)\n        .with_errors(|errors, _| {{\n            errors.report_all(rust_backend::facades::reporter());\n        }})\n        .create()\n}}\n",
        backend.application,
        with_dumps(&krate, "laravel_test_rust_backend")
    )?;
    rust.push_str(&tests.cases);
    write_if_changed(&home.join("tests/suite.rs"), rust.as_bytes())?;

    // As the batches of the PHP path: Forge where it is, else LLVM. Forge builds the crate cold in
    // about half the time and a third of the CPU, and what it makes runs as fast.
    let rustc = if let Some(path) = crate::codegen::configured_flags(&home) {
        println!(
            "LLVM compiles the crate, as {} has rustflags.",
            path.display()
        );
        crate::codegen::Rustc::llvm()?
    } else {
        crate::codegen::Rustc::select(&suite.config.codegen)?
    };
    println!("Compiling with {}.", rustc.name());
    // Its own build: the application's own target builds the dependencies unoptimized. Each
    // compiler keeps its own, so that falling back to LLVM rebuilds nothing of Forge's.
    let target = if rustc.name() == "Forge" {
        home.join("target/forge")
    } else {
        home.join("target")
    };
    let cargo = || {
        let mut command = Command::new("cargo");
        command
            .current_dir(&home)
            .args(["test", "--test", "suite"])
            .env("CARGO_TARGET_DIR", &target);
        rustc.cargo(&mut command);
        command
    };
    times.written = lap(&mut clock);
    let rows = computed_rows(suite, &home, &plan)?;
    let program = project.fit(super::browser::Side::Rust, &home.join("typed.rs"), &|| {
        Ok(cargo())
    })?;
    if let Some(program) = program {
        super::programs::clean(&target, &program);
    }
    times.compiled = lap(&mut clock);
    let mut command = cargo();
    command
        .arg("--")
        // --workers, as for the PHP path: --workers 1 runs the cases one after another.
        .arg(format!(
            "--test-threads={}",
            threads
                .unwrap_or(suite.config.workers.min(workers()))
                .max(1)
        ));
    // All of them: by the filters of [rust] cases; some files: by the names of their cases.
    if only.is_empty() {
        command.args(&backend.cases);
    } else {
        command.arg("--exact").args(&chosen);
    }
    if !notifies(&krate) {
        command.env("UNIT_NO_NOTIFICATIONS", "1");
    }
    // The PHP of a step is evaluated recursively, in a debug build: more than the 2 MiB of a test's thread.
    if std::env::var_os("RUST_MIN_STACK").is_none() {
        command.env("RUST_MIN_STACK", (16 << 20).to_string());
    }
    let failures = home.join("failures.txt");
    write_if_changed(&failures, b"")?;
    command.env("LARAVEL_TESTING_RS_RUST_FAILURES", &failures);
    // For the programs that the application starts itself, which inherit this. The ones of the tests have it whole.
    for (name, value) in php_env(suite) {
        if ["DB_HOST", "DB_PORT", "DB_USERNAME", "DB_PASSWORD"].contains(&name.as_str()) {
            command.env(name, value);
        }
    }
    command
        .env("APP_ENV", "testing")
        .env("DB_DATABASE", &suite.config.database);
    match rows {
        Some((mut php, rows)) => {
            // What it couldn't give, the cases say.
            php.wait()?;
            command.env("LARAVEL_TESTING_RS_ROWS", rows)
        }
        None => command.env_remove("LARAVEL_TESTING_RS_ROWS"),
    };
    match program_env(suite) {
        Some(environment) => command.env("LARAVEL_TESTING_RS_PROGRAM_ENV", environment),
        None => command.env_remove("LARAVEL_TESTING_RS_PROGRAM_ENV"),
    };
    let ran = super::skips::run(command, &failures)?;
    times.ran = lap(&mut clock);
    let mut names: BTreeMap<&str, (&str, &str)> = BTreeMap::new();
    for file in &plan {
        for (_, title, test) in &file.cases {
            names.insert(test, (file.path, title));
        }
    }
    print!("{}", ran.summary(chosen.len(), times.ran, &names));
    print!("{}", ran.failures());
    print!("{reasons}");
    println!("{times}");
    Ok(ran.success)
}

/// The Rust helpers of the project, or none, and their file: the queries that they make are no query of the application.
pub(super) fn helpers_module(path: Option<&Path>) -> String {
    let file = path
        .map(|path| path.display().to_string())
        .unwrap_or_default();
    let module = match path {
        Some(_) => format!("#[path = {file:?}]\npub mod helpers;\n"),
        None => "pub mod helpers {\n    pub fn helpers() -> Vec<(&'static str, super::rust_backend::Helper)> {\n        Vec::new()\n    }\n}\n".into(),
    };
    format!("{module}pub const HELPERS_FILE: &str = {file:?};\n")
}

/// A database on the server that this environment of PHP names.
pub(super) fn database_url(env: &BTreeMap<String, String>, driver: &str, database: &str) -> String {
    let given = |key: &str| env.get(key).filter(|value| !value.is_empty());
    let get = |key: &str, default: &str| given(key).cloned().unwrap_or_else(|| default.to_owned());
    let password = given("DB_PASSWORD")
        .map(|value| format!(":{}", userinfo(value)))
        .unwrap_or_default();
    let (scheme, user, port) = match driver {
        "pgsql" => ("postgres", "postgres", "5432"),
        "mariadb" => ("mariadb", "root", "3306"),
        _ => ("mysql", "root", "3306"),
    };
    format!(
        "{scheme}://{}{password}@{}:{}/{database}",
        userinfo(&get("DB_USERNAME", user)),
        get("DB_HOST", "127.0.0.1"),
        get("DB_PORT", port)
    )
}

/// Whether the application in Rust sends notifications through laravel-rust, whose fake is what the
/// evaluator reads. Of one with its own, nothing sent says nothing.
fn notifies(krate: &Path) -> bool {
    let names = |code: &str| {
        code.contains("laravel::notification")
            || code.contains("#[notification")
            || code.split("laravel::{").skip(1).any(|rest| {
                let names = rest.split(';').next().unwrap_or("");
                names
                    .split(|letter: char| !letter.is_alphanumeric() && letter != '_')
                    .any(|name| name == "notification")
            })
    };
    let mut pending = vec![krate.join("src")];
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                pending.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs")
                && fs::read_to_string(&path).is_ok_and(|code| names(&code))
            {
                return true;
            }
        }
    }
    false
}

/// What a step of the tests needs to know of their PHP.
pub(super) fn write_signatures(suite: &Suite, home: &Path) -> Result<()> {
    let mut signatures = signatures(&suite.root.join("tests"))?;
    signatures.push_str(&php_test_env(suite));
    write_if_changed(&home.join("signatures.rs"), signatures.as_bytes())
}

/// The parameters of the PHP functions and methods under the application's tests, for the named
/// arguments of a step: `("makeUser", &[("role", ""), ("projects", "[]")])`, each with its
/// default ("" when it has none). A method is `Class::method`.
fn signatures(tests: &Path) -> Result<String> {
    let mut files = Vec::new();
    let mut pending = vec![tests.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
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
    let mut seen = BTreeSet::new();
    let mut out = String::from(
        "// Written by `cargo laravel-test suite rust`: the PHP signatures of the tests' functions.\npub mod signatures {\n    pub static SIGNATURES: &[(&str, &[(&str, &str)])] = &[\n",
    );
    for file in files {
        let code = fs::read_to_string(&file).unwrap_or_default();
        for (name, params) in php_functions(&code) {
            if !seen.insert(name.clone()) {
                continue;
            }
            let params: Vec<String> = params
                .iter()
                .map(|(param, default)| format!("({param:?}, {default:?})"))
                .collect();
            writeln!(out, "        ({name:?}, &[{}]),", params.join(", "))?;
        }
    }
    out.push_str("    ];\n}\n");
    Ok(out)
}

/// The `APP_KEY` and `APP_CIPHER` the PHP tests run with, for the casts the evaluator encrypts as
/// Laravel does: the suite's `[env]`, then phpunit.xml's `<env>` or `<server>`, then
/// `.env.testing`. The application's `.env` is not read: its key is not the tests'.
fn php_test_env(suite: &Suite) -> String {
    let key = php_test_value(suite, "APP_KEY").filter(|key| !key.is_empty());
    let cipher = php_test_value(suite, "APP_CIPHER").filter(|cipher| !cipher.is_empty());
    // Only their names: a value may be a secret.
    let defined: Vec<String> = php_test_names(suite).into_iter().collect();
    format!(
        "\n// The APP_KEY and APP_CIPHER of the PHP tests, and the names of their variables.\npub mod php_env {{\n    pub static APP_KEY: Option<&str> = {key:?};\n    pub static APP_CIPHER: Option<&str> = {cipher:?};\n    pub static DEFINED: &[&str] = &{defined:?};\n}}\n"
    )
}

/// The variables that the PHP tests start with, which env() finds before one that `putenv()`
/// changes: those of the suite's `[env]`, of phpunit.xml, and of the one file that Laravel loads.
/// One that only the shell has is not here.
fn php_test_names(suite: &Suite) -> BTreeSet<String> {
    let mut names: BTreeSet<String> = suite.config.env.keys().cloned().collect();
    names.extend(suite.phpunit.variables().into_iter().map(|(name, ..)| name));
    let text = [".env.testing", ".env"]
        .iter()
        .find_map(|name| fs::read_to_string(suite.root.join(name)).ok());
    names.extend(
        env_lines(&text.unwrap_or_default())
            .into_iter()
            .map(|(name, _)| name),
    );
    names
}

/// The variables of a `.env`.
fn env_lines(text: &str) -> Vec<(String, String)> {
    let variable = |line: &str| {
        let (key, value) = line.split_once('=')?;
        let key = key.trim().trim_start_matches("export ").to_string();
        let value = value.trim().trim_matches('"').trim_matches('\'');
        (!key.starts_with('#')).then(|| (key, value.to_string()))
    };
    text.lines().filter_map(variable).collect()
}

/// A variable of the environment of the PHP tests.
pub(super) fn php_test_value(suite: &Suite, name: &str) -> Option<String> {
    if let Some(value) = suite.config.env.get(name) {
        return Some(value.clone());
    }
    let root = &suite.root;
    for file in super::phpunit::FILES {
        let Ok(xml) = fs::read_to_string(root.join(file)) else {
            continue;
        };
        for tag in xml
            .split('<')
            .filter(|tag| tag.starts_with("env ") || tag.starts_with("server "))
        {
            let attribute = |key: &str| {
                tag.split(&format!("{key}=\""))
                    .nth(1)
                    .and_then(|rest| rest.split('"').next())
            };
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
}

/// The functions of PHP code with their parameters: `name` or `Class::name`.
fn php_functions(code: &str) -> Vec<(String, Vec<(String, String)>)> {
    let bytes = code.as_bytes();
    let mut out = Vec::new();
    let mut class: Option<String> = None;
    let mut at = 0;
    let word_at = |at: usize, word: &str| {
        bytes[at..].starts_with(word.as_bytes())
            && (at == 0
                || !(bytes[at - 1].is_ascii_alphanumeric()
                    || bytes[at - 1] == b'_'
                    || bytes[at - 1] == b'$'))
            && bytes
                .get(at + word.len())
                .is_some_and(|b| b.is_ascii_whitespace())
    };
    let name_after = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        let start = at;
        while bytes
            .get(at)
            .is_some_and(|b| b.is_ascii_alphanumeric() || *b == b'_')
        {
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
            // The parameters, up to the parenthesis that closes them; brackets in strings and
            // comments don't count.
            let mut depth = 0;
            let mut close = None;
            let mut i = end;
            while i < bytes.len() {
                if let Some(length) = literal_at(code, i) {
                    i += length.max(1);
                    continue;
                }
                match bytes[i] {
                    b'(' | b'[' => depth += 1,
                    b')' | b']' => {
                        depth -= 1;
                        if depth == 0 {
                            close = Some(i);
                            break;
                        }
                    }
                    _ => {}
                }
                i += 1;
            }
            let Some(close) = close else {
                at = end + 1;
                continue;
            };
            let mut params = Vec::new();
            let (mut part, mut level) = (String::new(), 0);
            let inner = &code[end + 1..close];
            let mut j = 0;
            while j <= inner.len() {
                if let Some(length) = (j < inner.len()).then(|| literal_at(inner, j)).flatten() {
                    let length = length.max(1).min(inner.len() - j);
                    part.push_str(&inner[j..j + length]);
                    j += length;
                    continue;
                }
                let c = inner[j..].chars().next().unwrap_or(',');
                j += c.len_utf8().max(usize::from(j == inner.len()));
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
                            let param: String = head[dollar + 1..]
                                .chars()
                                .take_while(|c| c.is_alphanumeric() || *c == '_')
                                .collect();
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
            let indented = at > line_start
                && code[line_start..at]
                    .trim()
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_whitespace());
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

/// The length of the PHP string or comment that starts at `at`, if one does.
fn literal_at(code: &str, at: usize) -> Option<usize> {
    if !matches!(
        code.as_bytes().get(at),
        Some(b'\'' | b'"' | b'/' | b'#' | b'<')
    ) {
        return None;
    }
    source::skip_php_literal(&code[at..])
}

/// The cases of each file and those to run: of the files in `only`, the ones whose test name
/// contains a filter. The names and indices come from every file, so they are the same whichever
/// files are compiled.
fn plan<'a>(
    files: &[(&'a String, &'a serde_json::Value)],
    excluded: &BTreeMap<String, Vec<String>>,
    apart: &[Apart],
    only: &[String],
    filters: &[String],
) -> Result<Vec<FileCases<'a>>> {
    let mut names = std::collections::HashSet::new();
    let mut plan = Vec::new();
    for (index, (path, row)) in files.iter().enumerate() {
        let stem = Path::new(path.as_str())
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("test");
        let mut file = FileCases {
            path,
            cases: Vec::new(),
            chosen: Vec::new(),
            apart: Vec::new(),
        };
        for case in row["cases"].as_array().into_iter().flatten() {
            let (Some(function), Some(name)) = (case[0].as_str(), case[1].as_str()) else {
                bail!("Invalid case in {path}")
            };
            if excluded
                .get(path.as_str())
                .is_some_and(|left_out| source::excluded_case(name, left_out))
            {
                continue;
            }
            let test = test_name(stem, function, index, &mut names);
            let chosen = source::selected(only, path)
                && (filters.is_empty()
                    || filters.iter().any(|filter| test.contains(filter.as_str())));
            if let Some(entry) = apart.iter().position(|entry| entry.has(path, name)) {
                file.apart.extend(chosen.then_some(entry));
                continue;
            }
            if chosen {
                file.chosen.push(test.clone());
            }
            file.cases.push((function, name, test));
        }
        plan.push(file);
    }
    Ok(plan)
}

/// An entry of `not_applicable` without a case is an error: its test has another name now, or is gone. Only the entries
/// whose files were all selected can tell, as the others may have an old translation.
fn check_apart(
    apart: &[Apart],
    files: &[(&String, &serde_json::Value)],
    excluded: &BTreeMap<String, Vec<String>>,
    only: &[String],
) -> Result<()> {
    let whole = |entry: &&Apart| entry.files.iter().all(|path| source::selected(only, path));
    for entry in apart.iter().filter(whole) {
        let found = files.iter().any(|(path, row)| {
            let left_out = excluded.get(*path).map_or(&[][..], Vec::as_slice);
            let mut names = row["cases"].as_array().into_iter().flatten();
            names.any(|case| {
                case[1].as_str().is_some_and(|name| {
                    entry.has(path, name) && !source::excluded_case(name, left_out)
                })
            })
        });
        ensure!(
            found,
            "[[rust.not_applicable]] {} matches no case",
            entry.entry
        );
    }
    Ok(())
}

/// How many cases of a run don't apply, for its first line, and why, for its last ones.
fn not_applicable(apart: &[Apart], plan: &[FileCases]) -> (String, String) {
    let mut counts = vec![0; apart.len()];
    for entry in plan.iter().flat_map(|file| &file.apart) {
        counts[*entry] += 1;
    }
    let all: usize = counts.iter().sum();
    if all == 0 {
        return Default::default();
    }
    let mut reasons = format!("{all} don't apply to the application in Rust:\n");
    for (Apart { entry, .. }, count) in apart.iter().zip(counts).filter(|(_, count)| *count > 0) {
        reasons.push_str(&format!("- {count} of {entry}: {}\n", entry.reason));
    }
    (format!(", {all} don't apply"), reasons)
}

/// The class and the traits that `uses(...)->in(...)` of Pest.php gives to each file, from what
/// `suite contexts` wrote.
fn bases(suite: &Suite) -> BTreeMap<String, Vec<String>> {
    let answers: serde_json::Value = fs::read(suite.map().with_extension("answers.json"))
        .ok()
        .and_then(|text| serde_json::from_slice(&text).ok())
        .unwrap_or_default();
    let files = answers["files"].as_object().into_iter().flatten();
    files
        .filter_map(|(path, file)| {
            let traits = file["traits"].as_array().into_iter().flatten();
            let classes = std::iter::once(&file["base"]).chain(traits);
            file["base"].as_str()?;
            Some((
                path.clone(),
                classes
                    .filter_map(|class| Some(class.as_str()?.to_owned()))
                    .collect(),
            ))
        })
        .collect()
}

/// Whether the cases of the project begin in a database that has its rows already.
pub(super) fn begins_with_rows(root: &Path) -> bool {
    let Ok(files) = fs::read_dir(root.join("tests")) else {
        return false;
    };
    files.flatten().map(|file| file.path()).any(|path| {
        path.extension().is_some_and(|kind| kind == "php")
            && fs::read_to_string(path).is_ok_and(|code| names_transactions(&code))
    })
}

/// Whether the code names Laravel's DatabaseTransactions: whole, or in a list of imports.
fn names_transactions(code: &str) -> bool {
    let mut read = String::with_capacity(code.len());
    let mut rest = code;
    while let Some(next) = rest.chars().next() {
        if let Some(length) = source::skip_php_literal(rest) {
            rest = &rest[length..];
        } else {
            read.push(next);
            rest = &rest[next.len_utf8()..];
        }
    }
    let is_it = |text: &str| {
        text.strip_prefix("DatabaseTransactions")
            .is_some_and(|rest| {
                !rest.starts_with(|c: char| {
                    c.is_ascii_alphanumeric() || c == '_' || c == '\\' || !c.is_ascii()
                })
            })
    };
    read.split("Testing\\").skip(1).any(|after| {
        let list = after.trim_start().strip_prefix('{');
        match list.and_then(|list| list.split_once('}')) {
            Some((list, _)) => list.split(',').any(|name| is_it(name.trim_start())),
            None => is_it(after),
        }
    })
}

/// What the translated files give to the workspace.
struct Tests {
    /// The crates of the compiled files: the name and the library of each one.
    crates: BTreeMap<String, String>,
    /// Their cases, as the functions of tests/suite.rs.
    cases: String,
    /// The table with the PHP functions of every file.
    functions: String,
}

/// The crates of the compiled files with their cases, and the PHP functions of every file.
fn test_crates(
    tests: &Path,
    plan: &[FileCases],
    compile: Compile,
    bases: &BTreeMap<String, Vec<String>>,
) -> Result<Tests> {
    let mut modules: BTreeMap<&str, String> = BTreeMap::new();
    let mut cases = String::new();
    // The shared helpers' functions once, then each file's own: a case can call a function that
    // another file declares, so those of the files left out too.
    let mut functions: BTreeSet<String> =
        source::shared_php_functions(tests)?.into_iter().collect();
    for file in plan {
        let path = file.path;
        let source = source::rust_path(tests, path)?;
        let code = fs::read_to_string(&source).with_context(|| {
            format!(
                "Cannot read {}: translate the suite again",
                source.display()
            )
        })?;
        functions.extend(source::file_php_functions(&code)?);
        if !file.compiled(compile) {
            continue;
        }
        let mut uses = source::file_php_uses(&code)?;
        // The class and traits of its test case, whose properties and methods `$this` has.
        let own = source::file_php_context(&code);
        for class in bases.get(path).into_iter().flatten().chain(&own) {
            let given = format!("$this {class}");
            if !uses.contains(&given) {
                uses.push(given);
            }
        }
        // Its path, for the hooks that Pest.php gives to its folder.
        uses.push(format!("$file {path}"));
        // The class that it tests by its name, whose PHP says nothing of the application in Rust.
        let stem = Path::new(path).file_stem().and_then(|stem| stem.to_str());
        uses.extend(stem.and_then(|stem| Some(format!("$tests {}", stem.strip_suffix("Test")?))));
        // `__DIR__` and `__FILE__` are in the folder of the application, and this program runs in its own.
        let code = code.replace(
            "std::env::current_dir()",
            "rust_backend::environment::folder()",
        );
        let code = source::raising(&code)
            .with_context(|| format!("Cannot read the Rust of {}", source.display()))?;
        let module = module_name(path);
        writeln!(cases, "// {path}")?;
        for (function, title, test) in &file.cases {
            let call = if code.contains(&format!("pub async fn {function}(")) {
                format!("|| run({module}::{function}())")
            } else {
                format!("{module}::{function}")
            };
            writeln!(
                cases,
                "// {title}\n#[test]\nfn {test}() {{\n    rust_backend::run_case({test:?}, {title:?}, application, {module}::PHP_USES, {call});\n}}"
            )?;
        }
        // PHP_FILE tells the PHP of one file from that of another, and here no PHP runs.
        let code = format!(
            "// {path}\n#[rustfmt::skip]\npub mod {module} {{\nuse super::*;\nconst PHP_FILE: usize = 0;\npub const PHP_USES: &[&str] = &{uses:?};\n{code}\n}}\n"
        );
        modules.insert(path, code);
    }
    let mut crates: BTreeMap<String, String> = BTreeMap::new();
    let mut imports = String::new();
    for (name, paths) in groups(plan) {
        // A group with a file that this run leaves out gives a crate to each of the others: a file that doesn't compile
        // stops only the runs that choose it, and a run of one file doesn't change what the next of all of them has.
        let whole = paths.iter().all(|path| modules.contains_key(path));
        for path in paths {
            let Some(code) = modules.remove(path) else {
                continue;
            };
            let module = module_name(path);
            let krate = if whole { &name } else { &module };
            writeln!(imports, "use {krate}::{module};")?;
            crates
                .entry(krate.clone())
                .or_insert_with(|| {
                    format!("// Written by `cargo laravel-test suite rust`.\n{ATTRIBUTES}use laravel_test_evaluator::*;\n")
                })
                .push_str(&code);
        }
    }
    Ok(Tests {
        crates,
        cases: imports + &cases,
        functions: functions_table(&functions),
    })
}

/// The files that compile together, by the name of their crate. The hash of a path says where a group begins, so a file
/// that comes or goes changes its own group alone. rustc takes longer to start than to compile a small file.
fn groups<'a>(plan: &[FileCases<'a>]) -> BTreeMap<String, Vec<&'a str>> {
    const FILES: u64 = 8;
    const MOST: usize = 16;
    let mut groups: Vec<Vec<&str>> = Vec::new();
    for file in plan {
        match groups.last_mut() {
            Some(group) if group.len() < MOST && !path_hash(file.path).is_multiple_of(FILES) => {
                group.push(file.path);
            }
            _ => groups.push(vec![file.path]),
        }
    }
    groups
        .into_iter()
        .map(|group| (format!("group_{:016x}", path_hash(group[0])), group))
        .collect()
}

fn path_hash(path: &str) -> u64 {
    use sha2::Digest;
    let digest = sha2::Sha256::digest(path);
    digest[..8]
        .iter()
        .fold(0, |hash, byte| hash << 8 | u64::from(*byte))
}

/// The module of a test file, and its crate when it has one of its own. It depends on the path alone.
fn module_name(path: &str) -> String {
    let stem = Path::new(path).file_stem().and_then(|stem| stem.to_str());
    let stem: String = stem
        .unwrap_or("test")
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    format!("tests_{stem}_{:016x}", path_hash(path))
}

/// Writes the crates of the test files, and removes those of the files that are gone. The ones that this run leaves
/// out stay as they were.
fn write_test_crates(
    home: &Path,
    plan: &[FileCases],
    crates: &BTreeMap<String, String>,
) -> Result<()> {
    let files = home.join("files");
    for (name, library) in crates {
        write_if_changed(
            &files.join(name).join("Cargo.toml"),
            format!("# Written by `cargo laravel-test suite rust`.\n[package]\nname = {name:?}\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\n\n[dependencies]\nlaravel-test-evaluator = {{ path = \"../../evaluator\" }}\n").as_bytes(),
        )?;
        write_if_changed(&files.join(name).join("src/lib.rs"), library.as_bytes())?;
    }
    let mut known: BTreeSet<String> = plan.iter().map(|file| module_name(file.path)).collect();
    known.extend(groups(plan).into_keys());
    for entry in fs::read_dir(&files)? {
        let entry = entry?;
        if !known.contains(entry.file_name().to_string_lossy().as_ref()) {
            fs::remove_dir_all(entry.path())?;
        }
    }
    Ok(())
}

/// The attributes of the crates of the workspace: what is written has no style, nor uses all that it can.
const ATTRIBUTES: &str = "#![recursion_limit = \"512\"]\n#![allow(dead_code, private_interfaces, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens, unused_imports, unused_must_use, unreachable_code, non_snake_case, clippy::all)]\n";

/// The manifest of the workspace. What the tests need is a dependency of the tests alone: laravel-rust makes its test
/// databases again whenever the library with the migrations compiles again.
fn workspace_manifest(
    backend: &Backend,
    crates: &BTreeMap<String, String>,
    app: &str,
    laravel: &str,
) -> String {
    let files: String = crates
        .keys()
        .map(|name| format!("{name} = {{ path = \"files/{name}\" }}\n"))
        .collect();
    // Here, so that a path of the configuration still starts from this folder.
    let given: String = backend
        .dependencies
        .iter()
        .map(|(name, version)| format!("{name} = {version}\n"))
        .collect();
    format!(
        "# Written by `cargo laravel-test suite rust`.\n[package]\nname = \"laravel-test-rust-backend\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = false\n\n[dependencies]\nlaravel = {laravel}\n\n[dev-dependencies]\napp = {app}\nlaravel-test-evaluator = {{ path = \"evaluator\" }}\n{files}\n[[test]]\nname = \"suite\"\npath = \"tests/suite.rs\"\nharness = true\n\n[profile.dev]\ndebug = \"line-tables-only\"\n\n# The dependencies, the application included, optimized: a case runs several times faster, and\n# only the evaluator and the tests, which change, build unoptimized.\n[profile.dev.package.\"*\"]\nopt-level = 3\n{}{RELAY_PROFILE}\n[workspace]\n\n[workspace.dependencies]\n{given}",
        super::jobs::PROFILE,
    )
}

/// Each byte between a case and its database goes through the relay (unit/relay.rs). Nothing in it is of the project, so
/// it compiles once, and optimized it costs a case a fraction.
const RELAY_PROFILE: &str =
    "\n[profile.dev.package.laravel-test-relay]\nopt-level = 3\ncodegen-units = 1\n";

/// The crate of the relay in `home`.
fn write_relay(home: &Path) -> Result<()> {
    write_if_changed(
        &home.join("relay/src/lib.rs"),
        format!("// Written by `cargo laravel-test suite rust`.\n{ATTRIBUTES}include!(\"../../relay.rs\");\n").as_bytes(),
    )?;
    write_if_changed(
        &home.join("relay/Cargo.toml"),
        b"# Written by `cargo laravel-test suite rust`.\n[package]\nname = \"laravel-test-relay\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = \"build.rs\"\n\n[dependencies]\ntokio = { version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"net\", \"io-util\", \"time\", \"sync\"] }\n",
    )?;
    write_if_changed(&home.join("relay/build.rs"), BUILD.as_bytes())
}

fn write_evaluator_manifest(
    home: &Path,
    backend: &Backend,
    app: &str,
    laravel: &str,
) -> Result<()> {
    let given: String = backend
        .dependencies
        .keys()
        .map(|name| format!("{name} = {{ workspace = true }}\n"))
        .collect();
    let cargo = format!(
        "# Written by `cargo laravel-test suite rust`.\n[package]\nname = \"laravel-test-evaluator\"\nversion = \"0.0.0\"\nedition = \"2021\"\npublish = false\nbuild = \"build.rs\"\n\n[dependencies]\nlaravel_test_jobs = {{ package = \"laravel-test-jobs\", path = \"../jobs\" }}\nlaravel_test_relay = {{ package = \"laravel-test-relay\", path = \"../relay\" }}\napp = {app}\nlaravel = {laravel}\nlaravel_http = {{ package = \"laravel-rust-http\", version = \"*\" }}\nlaravel_core = {{ package = \"laravel-rust-core\", version = \"*\" }}\ntokio = {{ version = \"1\", features = [\"rt-multi-thread\", \"macros\", \"net\", \"io-util\", \"time\", \"sync\"] }}\nregex = \"1\"\nserde = \"1\"\nserde_json = \"1\"\ntracing = \"0.1\"\n{given}"
    );
    write_if_changed(&home.join("evaluator/Cargo.toml"), cargo.as_bytes())?;
    write_if_changed(&home.join("evaluator/build.rs"), BUILD.as_bytes())
}

/// The code of a generated file whose tables the linker joins: here they have only their types, and `facts` gets their
/// content, which is compiled with the cases. Most of it comes from the PHP of the tests, and a change of one of their
/// helpers would compile the evaluator again, and with it every test.
fn linked(code: &str, file: &str, facts: &mut String) -> Result<String> {
    let mut types = String::with_capacity(code.len());
    let mut from = 0;
    for table in source::tables(code)? {
        let symbol = format!("laravel_test_{file}_{}", table.name);
        types.push_str(&code[from..table.range.start]);
        // Without a content, the program doesn't link: a table can't be missing in silence.
        write!(
            types,
            "unsafe extern \"Rust\" {{ #[link_name = {symbol:?}] pub safe static {}: {}; }}",
            table.name,
            table.kind.replace('&', "&'static ")
        )?;
        writeln!(
            facts,
            "#[export_name = {symbol:?}]\npub static {}_{}: {} = {};",
            file.to_uppercase(),
            table.name,
            table.kind,
            table.value
        )?;
        from = table.range.end;
    }
    types.push_str(&code[from..]);
    Ok(types)
}

/// The harness owns the generated factory functions and their model table. The evaluator sees the
/// same model and factory types it defines, through the Rust linker symbols for those statics.
fn linked_factories(code: &str, facts: &mut String) -> Result<String> {
    let mut declarations = String::from("pub mod factories {\nuse crate::rust_backend::*;\n");
    let mut from = 0;
    for table in source::statics(code)? {
        let symbol = format!("laravel_test_factories_{}", table.name);
        writeln!(
            declarations,
            "unsafe extern \"Rust\" {{ #[link_name = {symbol:?}] pub safe static {}: {}; }}",
            table.name,
            table.kind.replace('&', "&'static ")
        )?;
        facts.push_str(&code[from..table.range.start]);
        writeln!(facts, "#[unsafe(export_name = {symbol:?})]")?;
        facts.push_str(&code[table.range.clone()]);
        from = table.range.end;
    }
    facts.push_str(&code[from..]);
    declarations.push_str("}\n");
    Ok(declarations)
}

/// The PHP functions of the files, which the evaluator runs when it reads all they do.
pub(super) fn functions_table(functions: &BTreeSet<String>) -> String {
    let rows: String = functions
        .iter()
        .map(|function| format!("    {},\n", source::raw_string(function)))
        .collect();
    format!("pub static PHP_FUNCTIONS: &[&str] = &[\n{rows}];\n")
}

/// The test function of a case: `{stem}__{function}`, a Rust identifier, with the file's index
/// when another folder has a file of the same name and case.
fn test_name(
    stem: &str,
    function: &str,
    index: usize,
    taken: &mut std::collections::HashSet<String>,
) -> String {
    let mut stem: String = stem
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if stem.is_empty() || stem.starts_with(|c: char| c.is_ascii_digit()) {
        stem.insert(0, '_');
    }
    let mut name = format!("{stem}__{function}");
    if !taken.insert(name.clone()) {
        name = format!("{stem}_{index}__{function}");
        taken.insert(name.clone());
    }
    name
}

/// A user or password in a URL's userinfo, percent-encoded (RFC 3986).
pub(super) fn userinfo(value: &str) -> String {
    value
        .bytes()
        .map(|byte| {
            if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
                (byte as char).to_string()
            } else {
                format!("%{byte:02X}")
            }
        })
        .collect()
}

pub(super) fn write_if_changed(path: &Path, content: &[u8]) -> Result<()> {
    if fs::read(path).ok().as_deref() != Some(content) {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(path, content)?;
    }
    Ok(())
}

// The application crate's package name and its laravel-rust requirement.
/// unit/backend.rs for the laravel-rust of the crate: before 0.5 it has no `lang`, and before 0.7 it
/// cannot fake what the application sleeps.
pub(super) fn evaluator(suite: &Suite, krate: Option<&Path>) -> Result<Vec<u8>> {
    let mut source = fs::read_to_string(suite.asset("unit/backend.rs"))?;
    let version = krate
        .and_then(|krate| app_package(krate).ok())
        .and_then(|(_, laravel)| {
            let version = laravel.strip_prefix("version = ")?;
            let version = version.trim_matches(|letter: char| !letter.is_ascii_digit());
            let mut parts = version.split('.');
            Some((
                parts.next()?.parse::<u32>().ok()?,
                parts.next()?.parse::<u32>().ok()?,
            ))
        });
    let is_before = |minor| version.is_some_and(|version| version < (0, minor));
    if is_before(5) {
        source = source.replace(
            "Some(laravel::lang::locale()).filter(|language| *language != laravel::config().app.locale)",
            "None",
        );
    }
    if is_before(7) {
        let start = source
            .find("    mod sleep {")
            .context("unit/backend.rs has no mod sleep")?;
        let length = source[start..]
            .find("\n    }\n")
            .context("the mod sleep of unit/backend.rs does not end")?
            + "\n    }\n".len();
        let none = fs::read_to_string(suite.asset("unit/no-sleep.rs"))?;
        source.replace_range(start..start + length, &none);
    }
    Ok(source.into_bytes())
}

pub(super) fn app_package(krate: &Path) -> Result<(String, String)> {
    let manifest: toml::Value = toml::from_str(&fs::read_to_string(krate.join("Cargo.toml"))?)?;
    let package = manifest["package"]["name"]
        .as_str()
        .context("The [rust] crate has no package name")?
        .to_string();
    let laravel = manifest
        .get("dependencies")
        .and_then(|deps| deps.as_table())
        .and_then(|deps| {
            deps.iter().find(|(name, spec)| {
                *name == "laravel-rust"
                    || spec.get("package").and_then(|p| p.as_str()) == Some("laravel-rust")
            })
        })
        .map(|(_, spec)| spec.clone())
        .context("The [rust] crate does not depend on laravel-rust")?;
    let requirement = match &laravel {
        toml::Value::String(version) => format!("version = {version:?}"),
        spec => match (spec.get("version"), spec.get("path"), spec.get("git")) {
            (_, Some(path), _) => format!(
                "path = {:?}",
                krate
                    .join(path.as_str().unwrap_or_default())
                    .display()
                    .to_string()
            ),
            (_, _, Some(git)) => {
                // The revision the application pins, else the default branch would build.
                let mut requirement = format!("git = {git}");
                for key in ["rev", "tag", "branch"] {
                    if let Some(value) = spec.get(key) {
                        write!(requirement, ", {key} = {value}")?;
                    }
                }
                requirement
            }
            (Some(version), _, _) => format!("version = {version}"),
            _ => bail!("Cannot read the laravel-rust requirement of the [rust] crate"),
        },
    };
    Ok((package, requirement))
}

// The tables of the PHP test database, without what pg_dump adds for psql or for the owner.
fn dump_schema(suite: &Suite) -> Result<Vec<u8>> {
    dump(
        &php_env(suite),
        &suite.config.database,
        begins_with_rows(&suite.root),
    )
}

/// The tables of a database, and with `rows` what they hold and where their sequences are.
pub(super) fn dump(env: &BTreeMap<String, String>, database: &str, rows: bool) -> Result<Vec<u8>> {
    let mut command = Command::new("pg_dump");
    command
        .args(if rows {
            [
                "--inserts",
                "--rows-per-insert=500",
                "--exclude-table-data=migrations",
            ]
            .as_slice()
        } else {
            ["--schema-only"].as_slice()
        })
        .args(["--no-owner", "--no-privileges", "--no-comments"])
        .arg(database);
    for (key, var) in [
        ("DB_HOST", "PGHOST"),
        ("DB_PORT", "PGPORT"),
        ("DB_USERNAME", "PGUSER"),
        ("DB_PASSWORD", "PGPASSWORD"),
    ] {
        if let Some(value) = env.get(key) {
            command.env(var, value);
        }
    }
    let output = command.answer().context("Cannot start pg_dump")?;
    ensure!(
        output.status.success(),
        "pg_dump of {} failed: {}",
        database,
        String::from_utf8_lossy(&output.stderr).trim()
    );
    Ok(clean_schema(&String::from_utf8(output.stdout)?).into_bytes())
}

// pg_dump's psql commands, settings and comments go; they come only between statements, so a
// line inside one (a function's body, a string of several lines) stays as it is. Laravel's
// `migrations` table goes too.
fn clean_schema(dump: &str) -> String {
    let mut statements = Vec::new();
    let mut sql = String::new();
    let mut open = false;
    let mut quote: Option<String> = None;
    for line in dump.split_inclusive('\n') {
        // A text keeps its \r\n, which str::lines() takes.
        let line = line.strip_suffix('\n').unwrap_or(line);
        let between = !open && quote.is_none();
        let skip = line.starts_with("--")
            || line.starts_with('\\')
            || line.starts_with("SET ")
            || line.starts_with("SELECT pg_catalog.set_config")
            || line.is_empty();
        if between && skip {
            continue;
        }
        sql.push_str(line);
        sql.push('\n');
        quotes(line, &mut quote);
        open = quote.is_some() || !line.trim_end().ends_with(';');
        if !open {
            statements.push(std::mem::take(&mut sql));
        }
    }
    statements.push(sql);
    // laravel-rust only empties the schema of the connection when it makes the database again.
    for sql in &mut statements {
        if let Some(schema) = sql.strip_prefix("CREATE SCHEMA ") {
            let name = schema.trim_end().trim_end_matches(';');
            *sql = format!("DROP SCHEMA IF EXISTS {name} CASCADE;\n{sql}");
        }
    }
    without_migrations(statements).concat()
}

// laravel-rust creates `migrations` before it runs a migration, whatever name config/database.php
// gives Laravel's: only that name collides, with its sequence and constraints. A table with other
// columns is the application's own, and leaving it out would hide that laravel-rust cannot have it.
fn without_migrations(mut statements: Vec<String>) -> Vec<String> {
    let laravels = statements.iter().any(|sql| {
        sql.strip_prefix("CREATE TABLE public.migrations (\n")
            .is_some_and(|body| {
                body.lines()
                    .take_while(|line| line.starts_with(' '))
                    .filter_map(|line| line.split_whitespace().next())
                    .eq(["id", "migration", "batch"])
            })
    });
    if laravels {
        statements.retain(|sql| {
            !sql.starts_with("SELECT pg_catalog.setval('public.migrations_id_seq',")
                && ![
                    "CREATE TABLE public.migrations",
                    "ALTER TABLE public.migrations",
                    "ALTER TABLE ONLY public.migrations",
                    "CREATE SEQUENCE public.migrations_id_seq",
                    "ALTER SEQUENCE public.migrations_id_seq",
                ]
                .iter()
                // The name ends there: pg_dump goes on with a space or on another line.
                .any(|start| {
                    sql.strip_prefix(start)
                        .is_some_and(|rest| rest.starts_with([' ', '\n']))
                })
        });
    }
    statements
}

// The quote (', ", $$ or $tag$) a line leaves open, after the one it was in. pg_dump doubles a
// quote inside its own kind, which closes it and opens it again.
fn quotes(line: &str, open: &mut Option<String>) {
    let bytes = line.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'$' {
            let tag_end = bytes[at + 1..]
                .iter()
                .position(|b| !(b.is_ascii_alphanumeric() || *b == b'_'))
                .map(|n| at + 1 + n);
            if let Some(end) = tag_end.filter(|end| {
                bytes[*end] == b'$' && !bytes.get(at + 1).is_some_and(u8::is_ascii_digit)
            }) {
                let tag = &line[at..=end];
                match open {
                    Some(current) if current == tag => *open = None,
                    Some(_) => {}
                    None => *open = Some(tag.to_owned()),
                }
                at = end + 1;
                continue;
            }
        }
        if let quote @ (b'\'' | b'"') = bytes[at] {
            match open {
                Some(current) if current.as_bytes() == [quote] => *open = None,
                Some(_) => {}
                None => *open = Some(char::from(quote).to_string()),
            }
        }
        at += 1;
    }
}

/// The rows of the data sets that only PHP can compute, which it writes while the cases compile: at each run, since a
/// row may be of the day or of chance. None when no case has one.
fn computed_rows(
    suite: &Suite,
    home: &Path,
    plan: &[FileCases],
) -> Result<Option<(std::process::Child, PathBuf)>> {
    let mut files = Vec::new();
    for file in plan.iter().filter(|file| !file.chosen.is_empty()) {
        if fs::read_to_string(source::rust_path(&suite.tests, file.path)?)?.contains("Suite::row(")
        {
            files.push(file.path);
        }
    }
    let (list, rows) = (home.join("rows.files"), home.join("rows.json"));
    let _ = fs::remove_file(&rows);
    if files.is_empty() {
        return Ok(None);
    }
    fs::write(&list, serde_json::to_vec(&files)?)?;
    let null = std::process::Stdio::null;
    let php = Command::new("php")
        .current_dir(&suite.root)
        .envs(suite.variables())
        .envs(&suite.config.env)
        .env("APP_ENV", "testing")
        .env("UNIT_JOBS", suite.config.workers.min(workers()).to_string())
        .args(["-d", "memory_limit=2G"])
        .arg(suite.asset("runner/datasets.php"))
        .args([&rows, &list])
        .arg("values")
        .stdin(null())
        .stdout(null())
        .spawn()
        .context("Cannot start php")?;
    Ok(Some((php, rows)))
}

/// What a program that a test starts has in its environment, as PHP says it when the suite starts it. Without an answer
/// the evaluator starts none. It goes in a variable and not in a file: some are secrets.
fn program_env(suite: &Suite) -> Option<String> {
    let output = Command::new("php")
        .current_dir(&suite.root)
        .envs(suite.variables())
        .envs(&suite.config.env)
        .env("APP_ENV", "testing")
        .env("PULSE_ENABLED", "false")
        .env("DB_DATABASE", &suite.config.database)
        .arg(suite.asset("runner/program-env.php"))
        .stdin(std::process::Stdio::null())
        .answer_with(std::process::Stdio::null())
        .ok()?;
    let said = String::from_utf8(output.stdout).ok()?;
    let said = said.lines().next_back()?;
    (output.status.success() && said.starts_with("{\"env\"")).then(|| said.to_owned())
}

// The database connection of the PHP tests: the application's .env, its .env.testing, this
// process's environment, the <env> of phpunit.xml and the suite's [env], each over the one
// before, as the PHP tests get them (the suite's [env] is set last when it starts PHP).
pub(super) fn php_env(suite: &Suite) -> BTreeMap<String, String> {
    let mut env = BTreeMap::new();
    for name in [".env", ".env.testing"] {
        let Ok(text) = fs::read_to_string(suite.root.join(name)) else {
            continue;
        };
        env.extend(env_lines(&text));
    }
    for key in ["DB_HOST", "DB_PORT", "DB_USERNAME", "DB_PASSWORD"] {
        if let Ok(value) = std::env::var(key) {
            env.insert(key.to_string(), value);
        }
    }
    // With the shell's value for those that phpunit.xml does not force.
    for (name, value) in suite.variables() {
        env.insert(name, value.to_string_lossy().into_owned());
    }
    env.extend(suite.config.env.clone());
    env
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_application_with_its_own_notifications_is_told_from_one_of_laravel_rust() {
        let base =
            std::env::temp_dir().join(format!("laravel-test-notifies-{}", std::process::id()));
        let file = base.join("src/people/notice.rs");
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        let says = |code: &str| {
            fs::write(&file, code).unwrap();
            notifies(&base)
        };
        let own =
            says("use laravel::{db, http};\npub trait Notification {}\nimpl Notification for A {}");
        let whole = says("use laravel::notification::Notifiable;");
        let grouped = says("use laravel::{\n    db,\n    notification,\n};");
        fs::remove_dir_all(&base).unwrap();
        assert!(!own && whole && grouped);
    }

    #[test]
    fn the_transactions_of_laravel_are_known_by_any_of_their_names() {
        let testing = "Illuminate\\Foundation\\Testing\\";
        for code in [
            "use T\\DatabaseTransactions;",
            "use T\\DatabaseTransactions as Rows;",
            "use T\\{RefreshDatabase,\n    DatabaseTransactions as Rows, WithFaker};",
            "uses(\\T\\DatabaseTransactions::class)->in('Feature');",
            "pest()->extend(TestCase::class)->use(\\T\\DatabaseTransactions::class);",
        ] {
            let code = code.replace("T\\", testing);
            assert!(names_transactions(&code), "{code}");
        }
        for code in [
            "use T\\RefreshDatabase;",
            "use T\\{RefreshDatabase, WithFaker}; class DatabaseTransactions {}",
            "use T\\DatabaseTransactionsManager;",
            "// use T\\DatabaseTransactions;",
            "use T\\{RefreshDatabase, /* DatabaseTransactions */ WithFaker};",
            "it('says T\\DatabaseTransactions;');",
        ] {
            let code = code.replace("T\\", testing);
            assert!(!names_transactions(&code), "{code}");
        }
    }

    #[test]
    fn factory_edits_leave_evaluator_declarations_unchanged() {
        let split = |answer: i32| {
            let code = format!(
                "pub mod factories {{\npub static MODELS: &[fn() -> i32] = &[factory];\nfn factory() -> i32 {{ {answer} }}\n}}\n"
            );
            let mut facts = String::new();
            let declarations = linked_factories(&code, &mut facts).unwrap();
            (declarations, facts)
        };
        let (before, before_facts) = split(1);
        let (after, after_facts) = split(2);
        assert_eq!(before, after);
        assert!(after.contains("pub safe static MODELS: &'static [fn() -> i32]"));
        assert!(after_facts.contains("#[unsafe(export_name = \"laravel_test_factories_MODELS\")]"));
        assert!(before_facts.contains("fn factory() -> i32 { 1 }"));
        assert!(after_facts.contains("fn factory() -> i32 { 2 }"));
    }

    #[test]
    fn plan_keeps_names_whichever_files_run() {
        let row = serde_json::json!({"cases": [["it_saves", "it saves"], ["it_fails", "it fails with data set \"(1)\""]]});
        let paths = [
            "tests/A/UserTest.php",
            "tests/B/UserTest.php",
            "tests/PostTest.php",
        ]
        .map(String::from);
        let files: Vec<_> = paths.iter().map(|path| (path, &row)).collect();
        let excluded = BTreeMap::from([(paths[2].clone(), vec!["it fails".to_string()])]);
        let names = |plan: &[FileCases]| {
            plan.iter()
                .map(|file| {
                    file.cases
                        .iter()
                        .map(|case| case.2.clone())
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>()
        };
        let chosen = |plan: &[FileCases]| {
            plan.iter()
                .map(|file| file.chosen.clone())
                .collect::<Vec<_>>()
        };

        let all = plan(&files, &excluded, &[], &[], &[]).unwrap();
        assert_eq!(
            names(&all),
            vec![
                vec!["UserTest__it_saves", "UserTest__it_fails"],
                vec!["UserTest_1__it_saves", "UserTest_1__it_fails"],
                vec!["PostTest__it_saves"],
            ]
        );
        assert!(all.iter().all(|file| file.chosen.len() == file.cases.len()));

        // By file and by [rust] cases: the second UserTest keeps its name without the first.
        let one = plan(
            &files,
            &excluded,
            &[],
            &paths[1..2],
            &["it_saves".to_string()],
        )
        .unwrap();
        assert_eq!(names(&one), names(&all));
        assert_eq!(
            chosen(&one),
            vec![vec![], vec!["UserTest_1__it_saves".to_string()], vec![]]
        );
        assert!(
            plan(&files, &excluded, &[], &[], &["nothing".to_string()])
                .unwrap()
                .iter()
                .all(|file| file.chosen.is_empty())
        );
    }

    #[test]
    fn crates_leave_out_files_but_not_their_functions() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("ATest.rs"), "use super::*;\nphp_items!(r#\"\n//functions\nfunction helper_of_a(int $x) { return $x; }\n\"#);\npub fn it_a() {}\n").unwrap();
        fs::write(
            dir.path().join("BTest.rs"),
            "php_use! {\n    App::Jobs::B;\n}\npub fn it_b() {}\n",
        )
        .unwrap();
        let paths = ["tests/ATest.php", "tests/BTest.php"].map(String::from);
        let rows = [
            serde_json::json!({"cases": [["it_a", "it a"]]}),
            serde_json::json!({"cases": [["it_b", "it b"]]}),
        ];
        let files: Vec<_> = paths.iter().zip(&rows).collect();
        let plan = plan(&files, &BTreeMap::new(), &[], &paths[1..], &[]).unwrap();

        let [a, b] = [0, 1].map(|file| module_name(&paths[file]));

        let selected = test_crates(dir.path(), &plan, Compile::Selected, &BTreeMap::new()).unwrap();
        // Alone: the group that it shares with ATest stays for the runs of both.
        assert_eq!(selected.crates.keys().collect::<Vec<_>>(), [&b]);
        let code = &selected.crates[&b];
        assert!(code.contains(&format!("mod {b} {{")), "{code}");
        assert!(
            !selected.cases.contains("fn ATest__it_a()")
                && selected.cases.contains("fn BTest__it_b()"),
            "{}",
            selected.cases
        );
        // The evaluator reads the classes a step names by the file's imports, and the hooks of its folder by its path.
        assert!(
            code.contains(r#"pub const PHP_USES: &[&str] = &["App\\Jobs\\B", "$file tests/BTest.php", "$tests B"];"#)
                && selected.cases.contains(&format!(
                    r#"run_case("BTest__it_b", "it b", application, {b}::PHP_USES, {b}::it_b);"#
                )),
            "{code}{}",
            selected.cases
        );
        // The case of BTest can call it.
        assert!(
            selected
                .functions
                .split_once("PHP_FUNCTIONS")
                .unwrap()
                .1
                .contains("function helper_of_a(int $x)"),
            "{}",
            selected.functions
        );

        let all = test_crates(dir.path(), &plan, Compile::All, &BTreeMap::new()).unwrap();
        let code: String = all.crates.into_values().collect();
        for part in [format!("mod {a} {{"), format!("mod {b} {{")] {
            assert!(code.contains(&part), "{part} is not in {code}");
        }
        for part in ["fn ATest__it_a()", "fn BTest__it_b()"] {
            assert!(all.cases.contains(part), "{part} is not in {}", all.cases);
        }
    }

    #[test]
    fn a_changed_test_changes_its_crate_alone() {
        let dir = tempfile::tempdir().unwrap();
        let paths: Vec<String> = (0..60).map(|n| format!("tests/T{n:02}Test.php")).collect();
        for n in 0..60 {
            fs::write(
                dir.path().join(format!("T{n:02}Test.rs")),
                "pub fn it_works() {}\n",
            )
            .unwrap();
        }
        let row = serde_json::json!({"cases": [["it_works", "it works"]]});
        let crates = |paths: &[String]| {
            let files: Vec<_> = paths.iter().map(|path| (path, &row)).collect();
            let plan = plan(&files, &BTreeMap::new(), &[], &[], &[]).unwrap();
            test_crates(dir.path(), &plan, Compile::Selected, &BTreeMap::new())
                .unwrap()
                .crates
        };
        let changed = |before: &BTreeMap<String, String>, now: &BTreeMap<String, String>| {
            now.iter()
                .filter(|(name, code)| before.get(*name) != Some(*code))
                .count()
        };
        let before = crates(&paths);
        assert!(before.len() > 2 && before.len() < 30, "{}", before.len());

        fs::write(
            dir.path().join("T30Test.rs"),
            "pub fn it_works() { panic!() }\n",
        )
        .unwrap();
        let now = crates(&paths);
        assert_eq!(changed(&before, &now), 1);
        // A file that goes, or comes, moves none of the other groups.
        let without: Vec<String> = [&paths[..30], &paths[31..]].concat();
        assert!(changed(&now, &crates(&without)) <= 2);
    }

    #[test]
    fn the_facts_have_what_the_evaluator_declares() {
        let code = "pub mod known {\n    pub static NAMES: &[(&str, &[&str])] = &[(\"a; b\", &[\"pub static X: &str = \"])];\n    pub static CALLS: &[(&str, fn())] = &[];\n}\n";
        let mut facts = String::new();
        let types = linked(code, "app", &mut facts).unwrap();
        // One with functions stays: they are the evaluator's.
        assert_eq!(
            types,
            "pub mod known {\n    unsafe extern \"Rust\" { #[link_name = \"laravel_test_app_NAMES\"] pub safe static NAMES: &'static [(&'static str, &'static [&'static str])]; }\n    pub static CALLS: &[(&str, fn())] = &[];\n}\n"
        );
        assert_eq!(
            facts,
            "#[export_name = \"laravel_test_app_NAMES\"]\npub static APP_NAMES: &[(&str, &[&str])] = &[(\"a; b\", &[\"pub static X: &str = \"])];\n"
        );
    }

    #[test]
    fn the_times_name_each_phase() {
        let seconds = Duration::from_secs;
        let mut times = Times {
            prepared: seconds(2),
            translated: seconds(1),
            read: seconds(2),
            written: seconds(1),
            compiled: seconds(4),
            ran: seconds(3),
            ..Times::default()
        };
        assert_eq!(
            times.to_string(),
            "Times: 10.0 s, 2.0 s preparing (tests 1.0 s, models 2.0 s), 1.0 s writing the crates, 4.0 s compiling, 3.0 s running the cases"
        );
        times.waited = seconds(5);
        assert!(
            times
                .to_string()
                .starts_with("Times: 15.0 s, 5.0 s waiting for another run, 2.0 s preparing")
        );
    }

    #[test]
    fn cases_that_do_not_apply_are_counted_apart() {
        let entries = |text: &str| {
            toml::from_str::<Backend>(&format!("crate = \"app\"\ntests = []\n{text}"))
                .map(|backend| backend.not_applicable)
        };
        let entry = |tests: &str, name: &str| {
            entries(&format!(
                "[[not_applicable]]\ntests = {tests:?}\n{name}reason = \"it reads the PHP\"\n"
            ))
            .unwrap()
        };
        assert!(entries("[[not_applicable]]\ntests = \"tests\"\n").is_err());

        let paths = ["tests/Arch/LayersTest.php", "tests/ArchTest.php"].map(String::from);
        let row = serde_json::json!({"cases": [["it_a", "it a"], ["it_a_b", "it a b"], ["it_c_1", "it c with data set \"(1)\""], ["it_c_2", "it c with data set \"(2)\""]]});
        let files: Vec<_> = paths.iter().map(|path| (path, &row)).collect();
        let none = BTreeMap::new();
        let all = BTreeSet::from(paths.clone());
        // The cases that run, and what is said of the others.
        let run = |entries: &[NotApplicable], only: &[String], filters: &[String]| {
            let apart = apart(entries, &all)?;
            check_apart(&apart, &files, &none, only)?;
            let plan = plan(&files, &none, &apart, only, filters)?;
            let chosen = plan.iter().map(|file| file.chosen.len()).sum::<usize>();
            // The harness runs all that the crate has, so it doesn't have them.
            let compiled = plan.iter().map(|file| file.cases.len()).sum::<usize>();
            anyhow::Ok((chosen, compiled, not_applicable(&apart, &plan).1))
        };
        let said = |count: usize, entry: &str| {
            format!(
                "{count} don't apply to the application in Rust:\n- {count} of {entry}: it reads the PHP\n"
            )
        };
        assert_eq!(run(&[], &[], &[]).unwrap(), (8, 8, String::new()));
        // A folder is not the start of a name.
        assert_eq!(
            run(&entry("tests/Arch", ""), &[], &[]).unwrap(),
            (4, 4, said(4, "tests/Arch"))
        );
        assert_eq!(
            run(&entry("tests/*Test.php", "name = \"it c\"\n"), &[], &[]).unwrap(),
            (4, 4, said(4, "tests/*Test.php (\"it c\")"))
        );
        // One name is not the start of another.
        assert_eq!(
            run(&entry("tests/ArchTest.php", "name = \"it a\"\n"), &[], &[]).unwrap(),
            (7, 7, said(1, "tests/ArchTest.php (\"it a\")"))
        );
        // Those that this run leaves out anyway are not told.
        let folder = entry("tests/Arch", "");
        assert_eq!(
            run(&folder, &paths[1..], &[]).unwrap(),
            (4, 4, String::new())
        );
        assert_eq!(
            run(&folder, &[], &["it_c".to_string()]).unwrap(),
            (2, 4, said(2, "tests/Arch"))
        );

        for (entry, error) in [
            (entry("tests/Gone", ""), "matches no test file"),
            (entry("tests/Arch", "name = \"it z\"\n"), "matches no case"),
        ] {
            let found = run(&entry, &[], &[]).unwrap_err().to_string();
            assert!(found.contains(error), "{found}");
        }
        let mut silent = entry("tests", "");
        silent[0].reason = " ".into();
        assert!(run(&silent, &[], &[]).is_err());
        // The file that this run doesn't translate may have the case now: the runs that choose it say.
        let renamed = entry("tests/Arch", "name = \"it z\"\n");
        let apart = apart(&renamed, &all).unwrap();
        assert!(check_apart(&apart, &files, &none, &paths[1..]).is_ok());
    }

    #[test]
    fn compile_defaults_to_the_selected_files() {
        let read = |extra: &str| {
            toml::from_str::<Backend>(&format!("crate = \"app\"\ntests = []\n{extra}"))
                .map(|backend| backend.compile == Compile::All)
        };
        assert!(!read("").unwrap());
        assert!(!read("compile = \"selected\"").unwrap());
        assert!(read("compile = \"all\"").unwrap());
        assert!(read("compile = \"some\"").is_err());
    }

    #[test]
    fn signatures_skip_brackets_in_strings() {
        let found = php_functions(
            "<?php\nfunction helper($prefix = '(', $end = \")\") {}\nfunction last($a = [1, 2]) {}\n",
        );
        assert_eq!(
            found,
            vec![
                (
                    "helper".to_string(),
                    vec![
                        ("prefix".to_string(), "'('".to_string()),
                        ("end".to_string(), "\")\"".to_string())
                    ]
                ),
                (
                    "last".to_string(),
                    vec![("a".to_string(), "[1, 2]".to_string())]
                ),
            ]
        );
        // No closing parenthesis: skipped, not a panic.
        assert!(php_functions("<?php\nfunction broken($a = '(' ").is_empty());
    }

    #[test]
    fn test_names_are_identifiers_and_unique() {
        let mut taken = std::collections::HashSet::new();
        assert_eq!(
            test_name("UserTest", "it_saves", 0, &mut taken),
            "UserTest__it_saves"
        );
        assert_eq!(
            test_name("UserTest", "it_saves", 3, &mut taken),
            "UserTest_3__it_saves"
        );
        assert_eq!(
            test_name("user-profileTest", "it_saves", 4, &mut taken),
            "user_profileTest__it_saves"
        );
        assert_eq!(
            test_name("2faTest", "it_saves", 5, &mut taken),
            "_2faTest__it_saves"
        );
    }

    #[test]
    fn userinfo_is_percent_encoded() {
        assert_eq!(userinfo("a/b:c@d"), "a%2Fb%3Ac%40d");
        assert_eq!(userinfo("plain-user_1.x~"), "plain-user_1.x~");
    }

    #[test]
    fn schema_keeps_function_bodies() {
        let dump = "SET statement_timeout = 0;\n-- comment\n\nCREATE FUNCTION f() RETURNS void AS $body$\nBEGIN\nSET LOCAL search_path TO reporting;\n-- inside\n\nEND;\n$body$ LANGUAGE plpgsql;\n\nCREATE TABLE t (\n    note text DEFAULT '\n-- kept'\n);\n";
        assert_eq!(
            clean_schema(dump),
            "CREATE FUNCTION f() RETURNS void AS $body$\nBEGIN\nSET LOCAL search_path TO reporting;\n-- inside\n\nEND;\n$body$ LANGUAGE plpgsql;\nCREATE TABLE t (\n    note text DEFAULT '\n-- kept'\n);\n"
        );
    }

    #[test]
    fn schema_keeps_the_ends_of_line_of_a_text() {
        let dump = "INSERT INTO public.t VALUES ('a\r\nb\r\n');\n";
        assert_eq!(clean_schema(dump), dump);
    }

    #[test]
    fn schema_makes_the_other_schemas_again() {
        assert_eq!(
            clean_schema("CREATE SCHEMA tenant_acme;\n"),
            "DROP SCHEMA IF EXISTS tenant_acme CASCADE;\nCREATE SCHEMA tenant_acme;\n"
        );
    }

    #[test]
    fn schema_leaves_out_laravels_migrations_table() {
        // As pg_dump 18 writes them.
        let table = |name: &str, columns: &str| {
            format!(
                "CREATE TABLE public.{name} (\n    id integer NOT NULL,\n{columns}\n);\nCREATE SEQUENCE public.{name}_id_seq\n    AS integer\n    START WITH 1\n    CACHE 1;\nALTER SEQUENCE public.{name}_id_seq OWNED BY public.{name}.id;\nALTER TABLE ONLY public.{name} ALTER COLUMN id SET DEFAULT nextval('public.{name}_id_seq'::regclass);\nALTER TABLE ONLY public.{name}\n    ADD CONSTRAINT {name}_pkey PRIMARY KEY (id);\n"
            )
        };
        let laravels = "    migration character varying(255) NOT NULL,\n    batch integer NOT NULL";
        let kept = format!(
            "{}CREATE FUNCTION public.f() RETURNS void AS $$\nBEGIN\nALTER TABLE public.migrations DISABLE TRIGGER ALL;\nEND;\n$$ LANGUAGE plpgsql;\n{}",
            table("data_migrations", laravels),
            table("migrations_log", laravels)
        );
        assert_eq!(
            clean_schema(&format!(
                "{}SELECT pg_catalog.setval('public.migrations_id_seq', 120, false);\n{kept}",
                table("migrations", laravels)
            )),
            kept
        );

        // The application's own table: the case fails with PostgreSQL's error, not without a table.
        let own = table("migrations", "    species text NOT NULL");
        assert_eq!(clean_schema(&own), own);
    }

    #[test]
    fn schema_keeps_a_string_of_several_lines_that_names_the_migrations_table() {
        let notes = "CREATE TABLE public.notes (\n    id integer,\n    note text DEFAULT 'it''s $$ before;\nALTER TABLE public.migrations DISABLE TRIGGER ALL;\n\n-- after'::text,\n    \"odd'name\" text\n);\n";
        let laravels = "CREATE TABLE public.migrations (\n    id integer NOT NULL,\n    migration character varying(255) NOT NULL,\n    batch integer NOT NULL\n);\n";
        let key = "\n-- Name: migrations_pkey\n\nALTER TABLE ONLY public.migrations\n    ADD CONSTRAINT migrations_pkey PRIMARY KEY (id);\n";
        assert_eq!(clean_schema(&format!("{laravels}{notes}{key}")), notes);
    }

    #[test]
    fn git_requirements_keep_their_revision() {
        let dir =
            std::env::temp_dir().join(format!("laravel-test-app-package-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("Cargo.toml"), "[package]\nname = \"api\"\n\n[dependencies]\nlaravel-rust = { git = \"https://example.com/laravel-rust\", rev = \"abc123\" }\n").unwrap();
        let (package, requirement) = app_package(&dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();
        assert_eq!(package, "api");
        assert_eq!(
            requirement,
            "git = \"https://example.com/laravel-rust\", rev = \"abc123\""
        );
    }
}
