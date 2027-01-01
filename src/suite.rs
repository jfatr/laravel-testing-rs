// `cargo laravel-test suite`: build and run a translated suite against the
// application, with the runner that this binary carries. Applications keep only
// their configuration (laravel-testing.toml) and a hook file.
use crate::process::Start;
use crate::{codegen, impact, migration, source, tia};

mod bisect;
mod browser;
mod check;
mod data;
mod doctor;
mod jobs;
mod order;
mod phpunit;
mod programs;
mod rust;
mod shard;
mod skips;
use anyhow::{Context, Result, bail, ensure};
use phpunit::Phpunit;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

const USAGE: &str = "Usage: cargo laravel-test suite init|doctor|test|translate|contexts|impact|build|run|pipeline|bisect|rust|browser|data [TEST_FILE_OR_FOLDER]... \
[--config laravel-testing.toml] [--output DIR] [--workers N] [--jobs N] [--cache DIR] [--timings FILE] [--report FILE] [--case NAME] [--timeout SECONDS] [--failed] [--retries N] [--shuffle] [--seed N] [--order FILE] [--shard PART/PARTS] [--tia] [--tia-map FILE] [--tia-granularity function|file] [--tia-record] [--changed FILE] [--check] [--assume HELPER]";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Config {
    /// The Laravel application, relative to the configuration file.
    root: PathBuf,
    /// The directory of the Rust tests, laid out like the application's tests directory.
    #[serde(default = "here")]
    tests: PathBuf,
    #[serde(default)]
    translate: Translate,
    /// The contexts map, written by `suite contexts`. Default: contexts.php beside the Rust tests.
    contexts: Option<PathBuf>,
    /// Class name prefix of the contexts map.
    #[serde(default = "prefix")]
    prefix: String,
    /// The project's hook file.
    hooks: Option<PathBuf>,
    /// A trait of the hook file that every context class uses.
    #[serde(rename = "trait")]
    project_trait: Option<String>,
    /// DB_DATABASE of the run. See is_test_database().
    database: String,
    /// Every database each worker gets its own copy of. Default: `[database]`.
    #[serde(default)]
    databases: Vec<String>,
    #[serde(default = "workers")]
    workers: usize,
    #[serde(default = "pools")]
    pools: usize,
    #[serde(default = "memory")]
    memory: String,
    #[serde(default = "yes")]
    reuse_postgres: bool,
    /// The prepare hook may copy the worker databases at the same time.
    #[serde(default)]
    parallel_prepare: bool,
    /// Build the suite database once and copy it for each worker, without hooks (PostgreSQL).
    template: Option<Template>,
    /// Send queries without server-side prepared statements.
    #[serde(default = "yes")]
    unprepared: bool,
    /// How a case that needs its own PHP process runs: "process" starts PHP
    /// again; "fork" forks the booted slot with a private temporary directory.
    #[serde(default = "fork")]
    isolated: String,
    #[serde(default = "yes")]
    cached_boot: bool,
    /// A case that needs its own PHP process leaves the other cases of its batch in the shared one.
    #[serde(default)]
    split_isolated: bool,
    /// The code generator of the compiled tests: "forge", where a release of it is known, or "llvm".
    #[serde(default = "forge")]
    codegen: String,
    /// Directories whose batches share the pool's boot.
    #[serde(default)]
    shared: Option<Vec<String>>,
    #[serde(default)]
    env: BTreeMap<String, String>,
    /// php.ini settings of the processes that run the cases. The JIT's are on unless set here.
    #[serde(default)]
    ini: BTreeMap<String, String>,
    #[serde(default)]
    fresh: Vec<Fresh>,
    #[serde(default)]
    limits: Vec<Limit>,
    /// Seconds that a case may run before its PHP process is ended. 0: no limit.
    #[serde(default)]
    timeout: u64,
    /// How --tia reads a changed file the map knows: "function" selects the tests that ran the
    /// changed functions; "file", the tests that ran any code of the file, as Pest does.
    #[serde(default = "function")]
    tia_granularity: String,
    /// The application in Rust that the tests of `tests` also run against (`suite rust`).
    rust: Option<rust::Backend>,
    /// `suite test` evaluates supported database steps in Rust, on the connection of each case.
    #[serde(default)]
    rust_data: bool,
    /// The browser tests whose data is written in Rust (`suite browser`).
    browser: Option<browser::Browser>,
}

/// How `migrate:fresh` fills the suite database that the workers copy.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template {
    /// Run the default seeder.
    #[serde(default)]
    seed: bool,
    /// Run this seeder class instead.
    seeder: Option<String>,
    /// More files and folders that the database is built from, relative to the application.
    #[serde(default)]
    paths: Vec<String>,
}

/// What the translator reads besides the test files, relative to the application.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Translate {
    /// Files with Pest's configuration, datasets and test functions. Globs are allowed.
    #[serde(default)]
    helpers: Vec<String>,
    /// Code whose constants, enums and traits the tests use.
    #[serde(default)]
    sources: Vec<String>,
    #[serde(default)]
    preserve_inactive: bool,
    /// Test files that are not translated: globs. `untranslated` says what happens to their tests.
    #[serde(default)]
    skip: Vec<String>,
    /// What happens to a test without a translation: "skip" names it and leaves it to Pest, and
    /// "php" runs it whole in PHP, with the others.
    #[serde(default)]
    untranslated: Untranslated,
}

#[derive(Clone, Copy, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Untranslated {
    #[default]
    Skip,
    Php,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Fresh {
    file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    os: Option<String>,
}

#[derive(Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
struct Limit {
    file: String,
    group: String,
    max: usize,
    #[serde(default)]
    tests: Vec<String>,
}

// As in suite.php: app_testing, testing.sqlite or :memory:, and not latest.
fn is_test_database(name: &str) -> bool {
    let name = name.to_lowercase();
    let stem = [".sqlite", ".sqlite3", ".db"]
        .iter()
        .find_map(|end| name.strip_suffix(end))
        .unwrap_or(&name);
    name == ":memory:"
        || ["testing", "test"].iter().any(|end| {
            stem.strip_suffix(end)
                .is_some_and(|start| !start.ends_with(|c: char| c.is_ascii_alphanumeric()))
        })
}

fn function() -> String {
    "function".into()
}

fn forge() -> String {
    "forge".into()
}
fn here() -> PathBuf {
    PathBuf::from(".")
}
fn prefix() -> String {
    "Context".into()
}
fn workers() -> usize {
    std::thread::available_parallelism().map_or(4, |n| n.get())
}
fn pools() -> usize {
    1
}
fn memory() -> String {
    "512M".into()
}
fn fork() -> String {
    "fork".into()
}
fn yes() -> bool {
    true
}

// What the pools run with; a project's [ini] replaces any value. A run of a few seconds of cases
// starts with an empty OPcache and ends before it, or the JIT, saves what filling it costs, so it
// has none unless compiled() gives it a folder. The
// processes of a pool fill it at the same time, which crashes PHP on ARM now and then (see
// crash.php). Tracing JIT: "function" can hang a worker.
fn ini(config: &BTreeMap<String, String>, millis: u64) -> BTreeMap<String, String> {
    let mut ini = if millis < SHORT_MILLIS {
        BTreeMap::from([("opcache.enable_cli".to_string(), "0".to_string())])
    } else {
        BTreeMap::from([
            ("opcache.jit".to_string(), "tracing".to_string()),
            ("opcache.jit_buffer_size".to_string(), "128M".to_string()),
        ])
    };
    // PCOV takes over how PHP runs each function, which turns the JIT off, and nothing here reads its coverage.
    ini.insert("pcov.enabled".to_string(), "0".to_string());
    ini.extend(config.clone());
    ini
}

// Where a short run keeps its PHP compiled for the next one (runner/compiled.php): beside what `suite
// test` keeps. Not with a project that sets OPcache itself.
fn compiled(config: &BTreeMap<String, String>, millis: u64, home: &Path) -> Option<PathBuf> {
    let own = config.keys().any(|name| name.starts_with("opcache."));
    (millis < COMPILED_MILLIS && !own && home.is_dir()).then(|| home.join("compiled"))
}

/// Up to here, compiled files are as fast as an OPcache in memory with its JIT, or faster.
const COMPILED_MILLIS: u64 = 40_000;
/// OPcache starts to pay between 10 and 30 s of cases, and its JIT at about 30 s.
const SHORT_MILLIS: u64 = 15_000;
/// What one more process costs a run: the copy of its databases and the first case it runs cold.
const PROCESS_MILLIS: u64 = 150;
/// A case that never ran counts as this long.
const UNKNOWN_MILLIS: u64 = 1_000;

// The processes that end the soonest a run of these cases: each one shares the work and adds its
// own cost. A run of long cases takes all the configured ones.
fn processes(millis: u64, cases: usize, most: usize) -> usize {
    let best = (millis as f64 / PROCESS_MILLIS as f64).sqrt().round() as usize;
    best.clamp(1, most.max(1)).min(cases.max(1))
}

// Each additional in-memory worker has its own PHP heap and SQLite state.
// Use the smallest pool within 3% of the fastest estimate, with at most
// one worker's startup cost in additional estimated wall time.
fn memory_processes(millis: u64, cases: usize, most: usize) -> usize {
    let fastest = processes(millis, cases, most);
    let elapsed =
        |count: usize| millis as f64 / count as f64 + (PROCESS_MILLIS * count as u64) as f64;
    let shortest = elapsed(fastest);
    let budget = (shortest * 0.03).min(PROCESS_MILLIS as f64);
    (1..fastest)
        .find(|&count| elapsed(count) <= shortest + budget)
        .unwrap_or(fastest)
}

// A pool takes whole batches: one without a batch only boots the application for nothing.
fn pools_for(workers: usize, batches: usize, configured: usize) -> usize {
    let pools = configured.min(batches).max(1);
    if workers.is_multiple_of(pools) {
        pools
    } else {
        1
    }
}

#[derive(Clone, Default)]
struct Options {
    phase: String,
    config_path: PathBuf,
    output: Option<PathBuf>,
    workers: Option<usize>,
    jobs: Option<usize>,
    cache: Option<PathBuf>,
    timings: Option<PathBuf>,
    report: Option<PathBuf>,
    /// Test files and folders. Empty: the whole suite.
    only: Vec<String>,
    /// An exact Pest case name for `suite browser`.
    browser_case: Option<String>,
    /// Only the cases that failed the last time they ran.
    failed: bool,
    /// Where `test` keeps the cases that failed.
    failures: Option<PathBuf>,
    /// Only the test files the change can affect.
    tia: bool,
    /// The changed files, one per line relative to the root, instead of git's.
    changed: Option<PathBuf>,
    /// The map of the files each test runs: --tia selects with it, --tia-record writes it.
    tia_map: Option<PathBuf>,
    tia_record: bool,
    /// Overrides the configuration's timeout.
    timeout: Option<u64>,
    /// Overrides the configuration's tia_granularity.
    tia_granularity: Option<String>,
    /// How many more times a failed case runs until it passes.
    retries: usize,
    /// Only this part of the test files, from 1, of so many.
    shard: Option<(usize, usize)>,
    /// The split that the part is of.
    split: Option<String>,
    /// --timings made the parts: written, the next part would read other durations.
    fixed_timings: bool,
    /// The cases in an order that the seed gives, instead of the longest first.
    shuffle: bool,
    /// What the random numbers of PHP, and --shuffle, come from. Each run takes a new one.
    seed: Option<u64>,
    /// The record of a run that `bisect` reads, instead of the last ones of the output folder.
    order: Option<PathBuf>,
    /// The only cases of some files that --failed runs.
    cases: Cases,
    /// `rust` reads the steps of the cases and says which ones it can run, instead of running them.
    check: bool,
    /// The helpers that --check counts as if the project had them.
    assumed: Vec<String>,
    /// The case that `bisect` looks into.
    victim: Option<String>,
}

fn options(args: &[String]) -> Result<Options> {
    let mut it = args.iter();
    let phase = it.next().context(USAGE)?.clone();
    ensure!(
        [
            "init",
            "doctor",
            "test",
            "translate",
            "build",
            "run",
            "pipeline",
            "contexts",
            "impact",
            "bisect",
            "rust",
            "browser"
        ]
        .contains(&phase.as_str()),
        USAGE
    );
    let mut o = Options {
        phase,
        config_path: "laravel-testing.toml".into(),
        ..Options::default()
    };
    while let Some(flag) = it.next() {
        if !flag.starts_with('-') {
            if o.phase == "bisect" {
                ensure!(o.victim.is_none(), "suite bisect takes one case");
                o.victim = Some(flag.clone());
                continue;
            }
            o.only.push(flag.clone());
            continue;
        }
        let switch = match flag.as_str() {
            "--check" => Some(&mut o.check),
            "--failed" => Some(&mut o.failed),
            "--shuffle" => Some(&mut o.shuffle),
            "--tia" => Some(&mut o.tia),
            "--tia-record" => Some(&mut o.tia_record),
            _ => None,
        };
        if let Some(switch) = switch {
            *switch = true;
            continue;
        }
        let value = it
            .next()
            .with_context(|| format!("{flag} needs a value. {USAGE}"))?;
        match flag.as_str() {
            "--config" => o.config_path = value.into(),
            "--output" => o.output = Some(value.into()),
            "--workers" => o.workers = Some(value.parse()?),
            "--jobs" => o.jobs = Some(value.parse()?),
            "--cache" => o.cache = Some(value.into()),
            "--timings" => o.timings = Some(value.into()),
            "--report" => o.report = Some(value.into()),
            "--case" if o.phase == "browser" => {
                ensure!(o.browser_case.is_none(), "suite browser takes one --case");
                o.browser_case = Some(value.clone());
            }
            "--timeout" => o.timeout = Some(value.parse()?),
            "--retries" => o.retries = value.parse()?,
            "--seed" => o.seed = Some(value.parse()?),
            "--order" => o.order = Some(value.into()),
            "--shard" => o.shard = Some(shard::parse(value)?),
            "--only" => o.only.push(value.clone()),
            "--assume" => o.assumed.push(value.clone()),
            "--changed" => o.changed = Some(value.into()),
            "--tia-map" => o.tia_map = Some(value.into()),
            "--tia-granularity" => o.tia_granularity = Some(value.clone()),
            _ => bail!("Unknown option {flag}. {USAGE}"),
        }
    }
    ensure!(
        !o.failed || o.phase == "test",
        "--failed goes with `suite test`, which keeps the cases that failed"
    );
    ensure!(
        !o.check || o.phase == "rust",
        "--check goes with `suite rust`"
    );
    ensure!(
        o.assumed.is_empty() || o.check,
        "--assume goes with `suite rust --check`"
    );
    // A map that records some cases of a file would forget what its other cases run.
    ensure!(
        !o.failed || !(o.tia || o.tia_record || o.changed.is_some()),
        "--failed does not go with --tia, --tia-record or --changed"
    );
    ensure!(
        o.retries == 0 || ["test", "pipeline"].contains(&o.phase.as_str()),
        "--retries goes with `suite test` and `suite pipeline`"
    );
    ensure!(
        o.shard.is_none()
            || !o.failed && ["test", "build", "run", "pipeline"].contains(&o.phase.as_str()),
        "--shard goes with `suite test`, `build`, `run` and `pipeline`, without --failed"
    );
    ensure!(
        !o.shuffle && o.seed.is_none() || ["test", "run", "pipeline"].contains(&o.phase.as_str()),
        "--shuffle and --seed go with `suite test`, `run` and `pipeline`"
    );
    ensure!(
        o.phase != "bisect" || !o.tia,
        "--tia does not go with `suite bisect`"
    );
    ensure!(
        o.phase != "bisect" || o.victim.is_some(),
        "suite bisect needs a case: `<test file>: <name>`, or a part of it that only that case has"
    );
    ensure!(
        o.order.is_none() || o.phase == "bisect",
        "--order goes with `suite bisect`"
    );
    // What --tia selects depends on the map and the git history of each machine.
    ensure!(
        o.shard.is_none() || !o.tia,
        "--shard does not go with --tia: machines that select other tests would leave some out"
    );
    o.fixed_timings = o.shard.is_some() && o.timings.is_some();
    Ok(o)
}

/// A temporary folder that goes away with this process: at its end or, if a signal killed it, when a
/// later run finds the lock of the folder free.
struct Temporary {
    folder: tempfile::TempDir,
    alive: fs::File,
}

impl Drop for Temporary {
    // A run that broke can have PHP processes that still write here: without the lock they end.
    fn drop(&mut self) {
        let _ = self.alive.unlock();
        for _ in 0..40 {
            match fs::remove_dir_all(self.path()) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    std::thread::sleep(std::time::Duration::from_millis(50));
                }
                _ => return,
            }
        }
    }
}

impl Temporary {
    const ALIVE: &str = "alive";
    /// What a dead run left can still have a PHP process that is ending, and a new one has no lock yet.
    const REST: std::time::Duration = std::time::Duration::from_secs(3600);

    fn new(prefix: &str) -> Result<Self> {
        Self::sweep(&std::env::temp_dir(), prefix, Self::REST);
        let folder = tempfile::Builder::new().prefix(prefix).tempdir()?;
        let alive = fs::File::create(folder.path().join(Self::ALIVE))?;
        alive.lock().context("Cannot lock the run")?;
        Ok(Temporary { folder, alive })
    }

    fn path(&self) -> &Path {
        self.folder.path()
    }

    // A folder that cannot be looked at, or deleted, is not this run's problem.
    fn sweep(root: &Path, prefix: &str, rest: std::time::Duration) {
        for entry in fs::read_dir(root).into_iter().flatten().flatten() {
            let ours = entry.file_name().to_string_lossy().starts_with(prefix)
                && entry.file_type().is_ok_and(|kind| kind.is_dir());
            if !ours {
                continue;
            }
            // Without the file it is a folder of something else.
            let alive = entry.path().join(Self::ALIVE);
            let old = fs::symlink_metadata(&alive)
                .and_then(|file| file.modified())
                .is_ok_and(|date| date.elapsed().is_ok_and(|age| age >= rest));
            if old && fs::File::open(&alive).is_ok_and(|file| file.try_lock().is_ok()) {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
}

struct Suite {
    config: Config,
    base: PathBuf,
    root: PathBuf,
    tests: PathBuf,
    phpunit: Phpunit,
    /// The test files that phpunit.xml has out of `tests/`.
    elsewhere: BTreeSet<String>,
    batches: Vec<PathBuf>,
    generated: PathBuf,
    assets: PathBuf,
    /// Both are in it.
    _temporary: Temporary,
}

impl Suite {
    fn load(path: &Path) -> Result<Self> {
        ensure!(
            path.exists(),
            "There is no {} here. In the folder of the Laravel application, `cargo laravel-test suite init` writes one; elsewhere, give its path in --config",
            path.display()
        );
        let text =
            fs::read_to_string(path).with_context(|| format!("Cannot read {}", path.display()))?;
        let mut config: Config =
            toml::from_str(&text).with_context(|| format!("Invalid {}", path.display()))?;
        let base = path
            .canonicalize()?
            .parent()
            .context("configuration directory")?
            .to_path_buf();
        let root = base
            .join(&config.root)
            .canonicalize()
            .context("The application root does not exist")?;
        ensure!(
            root.join("bootstrap/app.php").is_file(),
            "{} is not a Laravel application",
            root.display()
        );
        ensure!(
            is_test_database(&config.database),
            "The runner empties the database of the suite, so its name must end with testing or test, or be :memory: with SQLite: {:?} does not",
            config.database
        );
        source::RUST_DATA.store(config.rust_data, Ordering::Relaxed);
        config.project_trait = config.project_trait.filter(|name| !name.is_empty());
        if config.databases.is_empty() {
            config.databases.push(config.database.clone());
        }
        ensure!(
            config.databases.contains(&config.database),
            "databases must include database"
        );
        let tests = base
            .join(&config.tests)
            .canonicalize()
            .context("The Rust tests directory does not exist")?;
        let temporary = Temporary::new("laravel-testing-")?;
        let assets = temporary.path().join("assets");
        let generated = temporary.path().join("generated");
        fs::create_dir(&generated)?;
        migration::extract(&assets)?;
        let phpunit = Phpunit::read(&root)?;
        let elsewhere = phpunit.tests_elsewhere(&root)?;
        for path in &elsewhere {
            anyhow::ensure!(
                !root.join("tests").join(path).is_file(),
                "Two tests would write the same Rust file: {path} and tests/{path}"
            );
        }
        Ok(Suite {
            config,
            base,
            root,
            tests,
            phpunit,
            elsewhere,
            batches: Vec::new(),
            generated,
            assets,
            _temporary: temporary,
        })
    }

    fn backend(&self) -> Result<&rust::Backend> {
        self.config
            .rust
            .as_ref()
            .context("Add a [rust] section to run the tests against the application in Rust")
    }

    // tests/Feature/UserTest.php, from any way to write it: without .php, absolute, or the Rust file.
    fn select(&self, paths: &[String]) -> Result<Vec<String>> {
        let mut found = Vec::new();
        for given in paths {
            let mut path = PathBuf::from(given);
            if path.is_relative()
                && !self.root.join(&path).exists()
                && !self.root.join(format!("{given}.php")).exists()
                && path.exists()
            {
                path = path.canonicalize()?;
            }
            let relative = match (
                path.strip_prefix(&self.tests),
                path.strip_prefix(&self.root),
            ) {
                (Ok(rest), _) => {
                    let elsewhere = rest.with_extension("php");
                    if self.is_elsewhere(&elsewhere.to_string_lossy()) {
                        elsewhere
                    } else {
                        Path::new("tests").join(rest)
                    }
                }
                (_, Ok(rest)) => rest.to_path_buf(),
                _ => path.clone(),
            };
            let relative = relative
                .to_str()
                .context("test path")?
                .trim_start_matches("./")
                .trim_end_matches('/')
                .to_string();
            let relative = relative
                .strip_suffix(".rs")
                .map_or(relative.clone(), |name| format!("{name}.php"));
            let name = ["", "tests/"]
                .iter()
                .flat_map(|folder| {
                    [
                        format!("{folder}{relative}"),
                        format!("{folder}{relative}.php"),
                    ]
                })
                .find(|name| self.root.join(name).exists())
                .unwrap_or(relative);
            ensure!(
                name == "tests"
                    || !name.split('/').any(|part| part == "..")
                        && self.root.join(&name).exists()
                        && (name.starts_with("tests/") || self.is_elsewhere(&name)),
                "{given} is not a test file or folder of {}",
                self.root.display()
            );
            found.push(name);
        }
        Ok(found)
    }

    // Those of these test files that have no translation or that changed after it, themselves or a
    // file they took something from, such as the value of a constant.
    fn stale(&self, files: &[String]) -> Result<Vec<String>> {
        let known = manifest(&self.tests)?;
        let whole = self.config.translate.untranslated == Untranslated::Php;
        let left_out = self.left_out()?;
        let mut stale = Vec::new();
        let translator = crate::migration::translator();
        // Many tests share a source: each one is read once.
        let mut sources: BTreeMap<&str, Option<String>> = BTreeMap::new();
        for path in files {
            let row = known.get(path);
            let current = row.is_some_and(|row| row["translator"].as_str() == Some(translator));
            let source = row.and_then(|row| row["sha256"].as_str());
            let used = row.and_then(|row| row["sources"].as_object());
            let other = row.is_some_and(|row| {
                (row["untranslated"] == "php") != whole
                    || row["skip"].is_boolean() != left_out.contains(path)
            });
            if !current
                || other
                || source != Some(digest(&self.root.join(path))?.as_str())
                || used.into_iter().flatten().any(|(name, hash)| {
                    let found = sources
                        .entry(name)
                        .or_insert_with(|| source_digest(&self.root, name));
                    found.as_deref() != hash.as_str()
                })
            {
                stale.push(path.clone());
            }
        }
        Ok(stale)
    }

    // The contexts map of the configuration.
    fn map(&self) -> PathBuf {
        let map = match &self.config.contexts {
            Some(map) => self.resolve(map),
            None => self.tests.join("contexts.php"),
        };
        // As `tests` is, so that `--tia` sees whether it is there.
        let folder = map.parent().and_then(|folder| folder.canonicalize().ok());
        match (folder, map.file_name()) {
            (Some(folder), Some(name)) => folder.join(name),
            _ => map,
        }
    }

    // The version of contexts.php: what another one answered is asked for again.
    fn asker(&self) -> Result<String> {
        let mut hash = Sha256::new();
        hash.update(fs::read(self.asset("runner/contexts.php"))?);
        hash.update(fs::read(self.asset("unit/classes.php"))?);
        // Answers travel with the checkout. Composer installation paths do not.
        let mut shared = vec!["composer.lock".to_string()];
        shared.extend(phpunit::FILES.map(str::to_string));
        shared.extend(self.shared_test_files()?);
        for name in shared {
            let path = self.root.join(&name);
            if path.is_file() {
                hash.update(&name);
                hash.update(digest(&path)?);
            }
        }
        Ok(hex(&hash.finalize()[..8]))
    }

    // What Pest loads by itself before any test, and the usual base class: they can change the class, the traits and the groups of
    // all of them. The map follows the traits and the classes that a test names one by one.
    fn shared_test_files(&self) -> Result<BTreeSet<String>> {
        let mut files = BTreeSet::from(["Pest.php", "TestCase.php"].map(|n| format!("tests/{n}")));
        let mut folders = Vec::new();
        for name in ["Helpers", "Expectations"] {
            files.insert(format!("tests/{name}.php"));
            folders.push(self.root.join("tests").join(name));
        }
        while let Some(folder) = folders.pop() {
            if !folder.is_dir() || !follows_directory(&folder) {
                continue;
            }
            for entry in fs::read_dir(&folder)? {
                let path = entry?.path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|kind| kind == "php") {
                    files.insert(path.strip_prefix(&self.root)?.to_string_lossy().to_string());
                }
            }
        }
        Ok(files)
    }

    // The test files to ask Pest for before a run of `files`: the ones that changed since their
    // answer. Some(empty): all. None: nothing. `read`: also for a change in the other files that PHP read.
    fn to_ask(&self, files: &[String], read: bool) -> Result<Option<Vec<String>>> {
        if files.is_empty() {
            return Ok(None);
        }
        let answers = Answers::read(&self.map());
        if !answers.are_whole(&self.asker()?) {
            return Ok(Some(Vec::new()));
        }
        let old = |path: &String| !answers.is_current(&self.root, path);
        let ask: Vec<String> = files.iter().filter(|path| old(path)).cloned().collect();
        // What a test file gives to others, uses() or a trait, changes them too, selected or not.
        let gives: Vec<&String> = answers
            .files
            .iter()
            .filter_map(|(path, answer)| answer.elsewhere.then_some(path))
            .collect();
        let moved = |(file, source): (&String, &Source)| !same(&self.root, file, &source.sha256);
        if gives.iter().any(|path| old(path))
            || (!ask.is_empty() && !gives.is_empty())
            || answers.sources.iter().any(moved)
            // One that is gone gives no new answer: the tests that use it fail by themselves.
            || read
                && answers.read.iter().any(|(file, sha256)| {
                    self.root.join(file).is_file() && !same(&self.root, file, sha256)
                })
        {
            return Ok(Some(Vec::new()));
        }
        Ok((!ask.is_empty()).then_some(ask))
    }

    // The test files of [translate] skip.
    fn left_out(&self) -> Result<Vec<String>> {
        let mut globs = globset::GlobSetBuilder::new();
        for pattern in &self.config.translate.skip {
            globs.add(globset::Glob::new(pattern).context("[translate] skip")?);
        }
        let globs = globs.build()?;
        let mut files = self.test_files(&[])?;
        files.retain(|file| globs.is_match(file));
        Ok(files)
    }

    // Whether it is a test file out of `tests/`, or a folder with one.
    fn is_elsewhere(&self, path: &str) -> bool {
        self.elsewhere
            .iter()
            .any(|file| source::selected(&[path.to_string()], file))
    }

    // Whose cases can share the pool's boot. By default, all.
    fn shared(&self) -> Vec<String> {
        self.config.shared.clone().unwrap_or_else(|| {
            let mut shared = vec!["tests/".to_string()];
            shared.extend(self.elsewhere.iter().cloned());
            shared
        })
    }

    // The selected test files, or all of them. The path of a folder has everything in it.
    fn test_files(&self, only: &[String]) -> Result<Vec<String>> {
        let mut files = BTreeSet::new();
        let mut folders = Vec::new();
        for path in only {
            let selected = self.root.join(path);
            ensure!(
                selected.canonicalize()? == selected,
                "Linked test path: {}",
                selected.display()
            );
            if selected.is_dir() {
                folders.push((selected, false));
            } else if is_test(path) && selected.is_file() {
                files.insert(path.clone());
            }
        }
        files.extend(
            self.elsewhere
                .iter()
                .filter(|file| source::selected(only, file) && self.root.join(file).is_file())
                .cloned(),
        );
        let tests = self.root.join("tests");
        if only.is_empty() && tests.is_dir() {
            ensure!(!tests.is_symlink(), "Linked tests folder");
            folders.push((tests, false));
        }
        while let Some((folder, linked)) = folders.pop() {
            for entry in fs::read_dir(&folder)? {
                let entry = entry?;
                let path = entry.path();
                let kind = entry.file_type()?;
                if kind.is_symlink() && path.is_dir() && !follows_directory(&path) {
                    continue;
                }
                if kind.is_dir() || (kind.is_symlink() && path.is_dir()) {
                    folders.push((path, linked || kind.is_symlink()));
                } else {
                    let path = path.strip_prefix(&self.root)?.to_string_lossy().to_string();
                    if is_test(&path) {
                        ensure!(!kind.is_symlink() && !linked, "Linked test path: {path}");
                        files.insert(path);
                    }
                }
            }
        }
        Ok(files.into_iter().collect())
    }

    // PHP enums that changed after their translation.
    fn stale_enums(&self) -> Result<Vec<String>> {
        let mut stale = Vec::new();
        for item in source::read_enums(&self.tests.join(source::ENUMS))?.values() {
            let mut words = item.split_whitespace().skip(2);
            let (Some(class), Some(hash)) = (words.next(), words.next()) else {
                bail!("Invalid {}", source::ENUMS)
            };
            let file = self
                .root
                .join(
                    class
                        .replacen("App\\", "app\\", 1)
                        .replacen("Tests\\", "tests\\", 1)
                        .replace('\\', "/"),
                )
                .with_extension("php");
            if file.is_file() && digest(&file)? != hash {
                stale.push(class.to_string());
            }
        }
        Ok(stale)
    }

    // The translated enums must match their PHP, or the tests would assert old values.
    fn check_enums(&self) -> Result<()> {
        let stale = self.stale_enums()?;
        ensure!(
            stale.is_empty(),
            "Changed after their translation: {}. Run suite translate",
            stale.join(", ")
        );
        Ok(())
    }

    // The tests of each file that phpunit.xml's excluded groups leave out of the suite.
    fn excluded(&self) -> Result<BTreeMap<String, Vec<String>>> {
        // `suite contexts` writes the tests of the groups that phpunit.xml excludes.
        let path = self.map().with_file_name(EXCLUDED);
        if path.is_file() {
            return serde_json::from_slice(&fs::read(&path)?)
                .with_context(|| format!("Invalid {}", path.display()));
        }
        // Without the list, the tests Pest leaves out would run, such as load tests that never end.
        ensure!(
            !self.phpunit.excludes_groups(),
            "phpunit.xml leaves groups out of the suite, but {} is missing. Run suite contexts",
            path.display()
        );
        Ok(BTreeMap::new())
    }

    // Whether a run of these paths has a test. False: the files are there, but their tests are
    // skipped, in a group that phpunit.xml leaves out, or not translated.
    fn has_tests(&self, only: &[String]) -> Result<bool> {
        let excluded = self.excluded()?;
        let mut files = 0;
        for (path, row) in source::read_manifest(&self.tests)? {
            if !source::selected(only, &path) {
                continue;
            }
            files += 1;
            let left_out = excluded.get(&path).map_or(&[][..], Vec::as_slice);
            let mut cases = row["cases"].as_array().into_iter().flatten();
            if cases
                .any(|case| !source::excluded_case(case[1].as_str().unwrap_or_default(), left_out))
            {
                return Ok(true);
            }
        }
        // No file at all is a mistake in the path, which the plan reports.
        Ok(files == 0)
    }

    // Group the Rust tests into batches, after checking that they match the application's tests.
    // `cases`: the only cases to run of the files it has.
    fn plan(&mut self, only: &[String], cases: &Cases) -> Result<()> {
        let known = source::read_manifest(&self.tests)?;
        let missing: Vec<String> = self
            .test_files(only)?
            .into_iter()
            .filter(|path| !known.contains_key(path))
            .collect();
        ensure!(
            missing.is_empty(),
            "Not translated: {}. Run suite translate",
            missing.join(", ")
        );
        self.check_enums()?;
        let excluded = self.excluded()?;
        let fresh: Vec<&str> = self
            .config
            .fresh
            .iter()
            .map(|fresh| fresh.file.as_str())
            .collect();
        self.batches = source::generate(
            &self.tests,
            &self.generated,
            only,
            cases,
            &excluded,
            &fresh,
            &self.shared(),
        )?;
        Ok(())
    }

    // The test files a change can affect, among the selected ones; None: all of them.
    // `outside`: what the tests run besides the application, outside its root, which the map and
    // the source graph know nothing of (for `suite rust`, the application in Rust): a change to it
    // runs everything.
    fn impact(
        &self,
        only: &[String],
        changed: Option<Vec<tia::FileChange>>,
        map: Option<&Path>,
        granularity: tia::select::Granularity,
        outside: &[PathBuf],
    ) -> Result<Option<Vec<String>>> {
        let started = Instant::now();
        let map = map.and_then(recorded_map);
        if map.is_none() {
            println!("TIA: no recorded map; the source graph decides");
        }
        let changes = match changed {
            Some(changed) => Ok(changed),
            None => self.changes(map.as_ref().map(|map| map.commit.as_str()), outside),
        };
        let reached = |change: &tia::FileChange| {
            outside
                .iter()
                .any(|path| lexical(&self.root.join(&change.path)).starts_with(path))
        };
        let selection = match changes {
            Err(reason) => impact::Selection::Full(reason.to_string()),
            Ok(ref changes) if let Some(change) = changes.iter().find(|change| reached(change)) => {
                impact::Selection::Full(format!(
                    "{} changed, which the impact map does not cover",
                    change.path
                ))
            }
            Ok(changes) => {
                let routes = self.routes();
                if routes.is_none() {
                    println!(
                        "TIA: cannot list the routes; a change only routes reach runs everything"
                    );
                }
                let graph =
                    impact::Graph::build(&self.root, &self.test_files(&[])?, routes.as_ref());
                match &map {
                    Some(map) => {
                        let unread = impact::unread_outside(map, &changes);
                        if unread > 0 {
                            println!(
                                "TIA: no recorded test reads {unread} of the changed files, outside the application"
                            );
                        }
                        impact::select(map, &graph, &changes, granularity)
                    }
                    None => graph.select(
                        &changes
                            .into_iter()
                            .map(|change| change.path)
                            .collect::<Vec<_>>(),
                    ),
                }
            }
        };
        let elapsed = started.elapsed().as_secs_f64();
        Ok(match selection {
            impact::Selection::Full(reason) => {
                println!("TIA: full suite — {reason} ({elapsed:.1} s)");
                None
            }
            impact::Selection::Files(files) => {
                // A file without active cases has nothing to run, unless its translation is to change.
                let mut idle = self.idle()?;
                idle.retain(|file| files.contains(file));
                if !idle.is_empty() {
                    for file in self.stale(&idle.iter().cloned().collect::<Vec<_>>())? {
                        idle.remove(&file);
                    }
                }
                let of = self
                    .test_files(&[])?
                    .iter()
                    .filter(|file| source::selected(only, file))
                    .count();
                let files: Vec<String> = files
                    .into_iter()
                    .filter(|file| source::selected(only, file) && !idle.contains(file))
                    .collect();
                println!(
                    "TIA: {} of {of} test files to run ({elapsed:.1} s)",
                    files.len()
                );
                for file in files.iter().take(50) {
                    println!("  {file}");
                }
                if files.len() > 50 {
                    println!("  … +{} more", files.len() - 50);
                }
                Some(files)
            }
        })
    }

    // What changed in the application since the branch left its base, with its lines, relative to the
    // root, uncommitted and untracked files included; a Rust test stands for its PHP test file. The base:
    // the map's commit when this branch has it, else where the branch left TIA_BASE, else
    // origin/$GITHUB_BASE_REF, else the remote's default branch.
    // A change outside the root is relative to it (`../backend-rust/src/lib.rs`). Of other
    // repositories, only what is under one of `outside` counts.
    fn changes(&self, recorded: Option<&str>, outside: &[PathBuf]) -> Result<Vec<tia::FileChange>> {
        let git = |dir: &Path, args: &[&str]| -> Result<String> {
            let out = Command::new("git")
                .current_dir(dir)
                .args(args)
                .answer_with(Stdio::null())
                .context("Cannot start git")?;
            ensure!(out.status.success(), "git {} failed", args.join(" "));
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let base = match (std::env::var("TIA_BASE"), std::env::var("GITHUB_BASE_REF")) {
            (Ok(base), _) if !base.is_empty() => base,
            (_, Ok(branch)) if !branch.is_empty() => format!("origin/{branch}"),
            _ => git(&self.root, &["rev-parse", "--abbrev-ref", "origin/HEAD"])
                .map(|name| name.trim().to_string())
                .unwrap_or_else(|_| "origin/main".into()),
        };
        let fork = match recorded {
            Some(commit)
                if !commit.is_empty()
                    && git(&self.root, &["merge-base", "--is-ancestor", commit, "HEAD"])
                        .is_ok() =>
            {
                commit.to_string()
            }
            _ => git(&self.root, &["merge-base", &base, "HEAD"])
                .map_err(|_| anyhow::anyhow!("no common history with {base}"))?
                .trim()
                .to_string(),
        };
        let top = tia::git::toplevel(&self.root)?;
        let mut changes = self.changes_since(&fork)?;
        // What the tests run from another repository (a [rust] crate checked out beside the
        // application): its own changes since its fork from the base; all of it when they can't be read.
        let up = "../".repeat(self.root.components().count().saturating_sub(1));
        let relative =
            |file: &Path| format!("{up}{}", file.strip_prefix("/").unwrap_or(file).display());
        // Each repository's changes are read once, however many of its paths the tests run.
        let mut repositories: BTreeMap<PathBuf, Option<Vec<tia::FileChange>>> = BTreeMap::new();
        for path in outside.iter().filter(|path| !path.starts_with(&top)) {
            let dir = if path.is_dir() {
                path.clone()
            } else {
                path.parent()
                    .map(Path::to_path_buf)
                    .unwrap_or_else(|| path.clone())
            };
            let found = tia::git::toplevel(&dir).ok().and_then(|other| {
                let read = repositories
                    .entry(other.clone())
                    .or_insert_with(|| {
                        let fork = tia::git::merge_base(&other, &base, "HEAD")
                            .or_else(|_| tia::git::merge_base(&other, "origin/HEAD", "HEAD"))
                            .ok()?;
                        tia::git::changes_since(&other, fork.trim()).ok()
                    })
                    .as_ref()?;
                Some(
                    read.iter()
                        .filter_map(|change| {
                            let file = other.join(&change.path);
                            file.starts_with(path).then(|| tia::FileChange {
                                path: relative(&file),
                                ..change.clone()
                            })
                        })
                        .collect::<Vec<_>>(),
                )
            });
            match found {
                Some(found) => changes.extend(found),
                None => changes.push(tia::FileChange {
                    path: relative(path),
                    kind: tia::ChangeKind::Modified,
                    hunks: Vec::new(),
                }),
            }
        }
        if !self.tests.starts_with(&self.root) {
            let mut files: Vec<String> = git(
                &self.tests,
                &["diff", "--name-only", "--no-renames", "--relative", &fork],
            )?
            .lines()
            .map(String::from)
            .collect();
            files.extend(
                git(&self.tests, &["ls-files", "--others", "--exclude-standard"])?
                    .lines()
                    .map(String::from),
            );
            // Its answers change with each test. What they change for others is in the map.
            let answers = Answers::path(&self.map());
            for file in files {
                if let Some(test) = file.strip_suffix(".rs") {
                    let elsewhere = format!("{test}.php");
                    changes.push(tia::FileChange {
                        path: if self.elsewhere.contains(&elsewhere) {
                            elsewhere
                        } else {
                            format!("tests/{elsewhere}")
                        },
                        kind: tia::ChangeKind::Modified,
                        hunks: Vec::new(),
                    });
                } else if file != "manifest.json"
                    && file != source::ENUMS
                    && answers != self.tests.join(&file)
                {
                    bail!("the Rust tests' {file} changed");
                }
            }
        }
        Ok(changes)
    }

    // What the working tree changes of the application's repository since a commit, relative to the root.
    fn changes_since(&self, commit: &str) -> Result<Vec<tia::FileChange>> {
        let top = tia::git::toplevel(&self.root)?;
        let prefix = tia::git::git(&self.root, &["rev-parse", "--show-prefix"])?;
        let up = "../".repeat(Path::new(&prefix).components().count());
        let mut changes = tia::git::changes_since(&top, commit)?;
        for change in &mut changes {
            change.path = match change.path.strip_prefix(&prefix) {
                Some(path) => path.to_string(),
                None => format!("{up}{}", change.path),
            };
        }
        Ok(changes)
    }

    // The files whose translation has no active case, or only cases phpunit.xml leaves out.
    fn idle(&self) -> Result<BTreeSet<String>> {
        if !self.tests.join("manifest.json").is_file() {
            return Ok(BTreeSet::new());
        }
        let excluded = self.excluded()?;
        let mut idle = BTreeSet::new();
        for (path, mut row) in source::read_manifest(&self.tests)? {
            if let Some(left_out) = excluded.get(&path) {
                source::leave_out(&mut row, left_out);
            }
            if row["cases"].as_array().is_some_and(Vec::is_empty) {
                idle.insert(path);
            }
        }
        Ok(idle)
    }

    // phpunit.xml's variables, with the shell's value for those that it does not force.
    fn variables(&self) -> Vec<(String, std::ffi::OsString)> {
        case_env(
            self.phpunit.variables(),
            nightwatch(&self.root, &self.phpunit),
            |name| std::env::var_os(name),
        )
    }

    // `php artisan route:list --json`, booted as the suite boots.
    fn routes(&self) -> Option<Value> {
        let mut command = Command::new("php");
        command.envs(self.variables());
        let out = command
            .current_dir(&self.root)
            .envs(&self.config.env)
            .env("APP_ENV", "testing")
            .env("PULSE_ENABLED", "false")
            .args(["-d", "memory_limit=2G", "artisan", "route:list", "--json"])
            .stdin(Stdio::null())
            .answer_with(Stdio::null())
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let text = String::from_utf8_lossy(&out.stdout);
        serde_json::from_str(&text[text.find('[')?..]).ok()
    }

    // The laravel_tia extension for the PHP the suite runs, built once per PHP build and kept in the cache.
    fn tia_extension(&self, cache: &Path) -> Result<PathBuf> {
        let php = Command::new("php").args(["-r", "echo PHP_VERSION, '-', PHP_ZTS, PHP_DEBUG, '-', PHP_OS_FAMILY, '-', php_uname('m');"]).answer()?;
        ensure!(php.status.success(), "Cannot run php");
        let mut hash = Sha256::new();
        hash.update(&php.stdout);
        for name in ["tia/extension.lock", "tia/extension.toml", "tia/src/lib.rs"] {
            hash.update(fs::read(self.asset(name))?);
        }
        let dir = cache.join("tia").join(&hex(&hash.finalize())[..16]);
        let library = dir
            .join("target/release")
            .join(if cfg!(target_os = "macos") {
                "liblaravel_tia.dylib"
            } else {
                "liblaravel_tia.so"
            });
        // prune_cache removes the builds no run has used for two weeks.
        let mark = || fs::write(dir.join("used"), b"");
        // One that PHP cannot load is built again: the headers it was built with may be fixed by now.
        if library.is_file() && loads(&library)? {
            let _ = mark();
            return Ok(library);
        }
        // The headers of this PHP: the first php-config on PATH can be of another version.
        let php_config = match std::env::var_os("PHP_CONFIG") {
            Some(path) => Some(path.into()),
            None => php_config()?,
        };
        same_php(php_config.as_deref().unwrap_or(Path::new("php-config")))?;
        let source = dir.join("source");
        fs::create_dir_all(source.join("src"))?;
        // The manifest is kept under another name so that cargo packages it inside this crate.
        for (asset, name) in [
            ("extension.lock", "Cargo.lock"),
            ("extension.toml", "Cargo.toml"),
            ("src/lib.rs", "src/lib.rs"),
        ] {
            fs::copy(self.asset(&format!("tia/{asset}")), source.join(name))?;
        }
        let mut command = Command::new("cargo");
        command
            .current_dir(&source)
            .args(["build", "--release", "--locked", "--quiet"])
            .env("CARGO_TARGET_DIR", dir.join("target"));
        if let Some(php_config) = php_config {
            command.env("PHP_CONFIG", php_config);
        }
        if cfg!(target_os = "macos") {
            // PHP resolves the engine's symbols when it loads the extension.
            command.env(
                "RUSTFLAGS",
                "-C link-arg=-undefined -C link-arg=dynamic_lookup",
            );
        }
        let started = Instant::now();
        ensure!(
            command.finish().context("Cannot start cargo")?.success(),
            "Cannot build the laravel_tia extension (it needs php-config and libclang)"
        );
        // PHP only warns about an extension it cannot load, and the run would record nothing.
        if !loads(&library)? {
            fs::remove_file(&library)?;
            bail!(
                "php cannot load the laravel_tia extension: set PHP_CONFIG to the php-config of the php on PATH"
            );
        }
        println!(
            "TIA: built the laravel_tia extension in {:.1} s",
            started.elapsed().as_secs_f64()
        );
        mark()?;
        Ok(library)
    }

    fn asset(&self, name: &str) -> PathBuf {
        self.assets.join(name)
    }

    fn resolve(&self, path: &Path) -> PathBuf {
        self.base.join(path)
    }
}

/// The php-config installed beside the php on PATH.
fn php_config() -> Result<Option<PathBuf>> {
    let php = Command::new("php")
        .args(["-r", "echo realpath(PHP_BINARY);"])
        .answer()?;
    let binary = PathBuf::from(String::from_utf8_lossy(&php.stdout).into_owned());
    // php8.4 goes with php-config8.4.
    let suffix = binary
        .file_name()
        .and_then(|name| name.to_str())
        .and_then(|name| name.strip_prefix("php"))
        .unwrap_or_default();
    Ok(Some(binary.with_file_name(format!("php-config{suffix}"))).filter(|path| path.is_file()))
}

/// Fails when php-config is of another PHP than the php on PATH: it cannot load what is built with those
/// headers. The releases of a minor version load the same extensions. The build tells of a php-config
/// that does not run.
fn same_php(php_config: &Path) -> Result<()> {
    let version = |command: &mut Command| {
        let output = command.answer().ok().filter(|out| out.status.success())?;
        // PHP can print a warning of its configuration first.
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        text.lines().last().map(String::from)
    };
    let minor = |version: &str| version.splitn(3, '.').take(2).collect::<Vec<_>>().join(".");
    if let Some(headers) = version(Command::new(php_config).arg("--version"))
        && let Some(php) = version(Command::new("php").args(["-r", "echo PHP_VERSION;"]))
    {
        ensure!(
            minor(&headers) == minor(&php),
            "php is {php} but {} is of PHP {headers}: set PHP_CONFIG to the php-config of PHP {php}, or put that php first on PATH",
            php_config.display()
        );
    }
    Ok(())
}

/// The map of a run of the suite; None for one of another kind, or that an earlier version recorded
/// without the files each test reads.
fn recorded_map(path: &Path) -> Option<tia::Map> {
    let map = tia::Map::load(path).ok()?;
    let php = map
        .binaries
        .first()
        .is_some_and(|binary| binary.kind == "php");
    if map.format != tia::FORMAT || !php {
        return None;
    }
    if map.reads.is_none() {
        println!(
            "::warning::TIA: {} lacks the files each test reads, since an earlier version recorded it: record it again",
            path.display()
        );
        return None;
    }
    Some(map)
}

/// Whether the php on PATH runs with the extension.
fn loads(extension: &Path) -> Result<bool> {
    let php = Command::new("php")
        .arg("-d")
        .arg(format!("extension={}", extension.display()))
        .args([
            "-r",
            "echo function_exists('laravel_tia_take') ? 'loaded' : '';",
        ])
        .answer()?;
    Ok(php.status.success() && String::from_utf8_lossy(&php.stdout).ends_with("loaded"))
}

// The path without its `.` and `..`, as written: `/a/b/../c` is `/a/c`.
fn lexical(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::ParentDir => {
                out.pop();
            }
            std::path::Component::CurDir => {}
            other => out.push(other),
        }
    }
    out
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn digest_text(text: &str) -> String {
    hex(&Sha256::digest(text)[..16])
}

pub(crate) fn digest(path: &Path) -> Result<String> {
    Ok(hex(&Sha256::digest(fs::read(path).with_context(|| {
        format!("Cannot read {}", path.display())
    })?)))
}

// The digest of a source as the translation records it (usedSources in migration/unit/sources.php):
// of a file, of all the PHP files of a folder, whose name ends in a slash, or of a variable of the
// process (`env:NAME`). None: it is not there.
fn source_digest(root: &Path, name: &str) -> Option<String> {
    if let Some(variable) = name.strip_prefix("env:") {
        let value = std::env::var_os(variable)?;
        return Some(hex(&Sha256::digest(value.as_encoded_bytes())));
    }
    let path = root.join(name);
    if !name.ends_with('/') {
        return digest(&path).ok();
    }
    let mut lines = Vec::new();
    let mut folders = vec![path.clone()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(folder).ok()? {
            let entry = entry.ok()?;
            let (kind, file) = (entry.file_type().ok()?, entry.path());
            if kind.is_dir() {
                folders.push(file);
            } else if kind.is_file() && entry.file_name().as_encoded_bytes().ends_with(b".php") {
                let relative = file.strip_prefix(&path).ok()?.to_str()?;
                lines.push(format!("{relative}\0{}\n", digest(&file).ok()?));
            }
        }
    }
    lines.sort();
    Some(hex(&Sha256::digest(lines.concat())))
}

fn report_line(line: &str) {
    println!("{line}");
    if let Some(summary) = std::env::var_os("GITHUB_STEP_SUMMARY")
        && let Ok(mut out) = fs::OpenOptions::new().append(true).open(summary)
    {
        let _ = writeln!(out, "{line}\n");
    }
}

fn read_json(path: &Path) -> Result<Value> {
    serde_json::from_slice(
        &fs::read(path).with_context(|| format!("Cannot read {}", path.display()))?,
    )
    .with_context(|| format!("Invalid JSON in {}", path.display()))
}

// --- build -----------------------------------------------------------------

struct Build<'a> {
    suite: &'a Suite,
    output: PathBuf,
    cache: Option<PathBuf>,
    shared: Vec<u8>,
    ready: Option<PathBuf>,
    // The compiled runtime that every batch links, and its digest.
    runtime: PathBuf,
    runtime_digest: String,
    rustc: codegen::Rustc,
}

// A library for a group, or the executable of a lone batch.
struct Compiled {
    name: String,
    dest: PathBuf,
    krate: String,
    artifact: PathBuf,
    standalone: bool,
    digest: String,
    cases: usize,
    // Its active and inactive cases, sorted, that the binary must list.
    expected: Vec<String>,
    hit: bool,
}

// The runtime, its testing API and the batch runner, compiled once per build as the crate
// that each batch imports. The macros are exported only from here (cfg unit_runtime).
const RUNTIME_ROOT: &str = "#![forbid(unsafe_code)]\n#![allow(dead_code, unused_variables, unused_assignments, unused_macros, unused_mut, unused_parens)]\ninclude!(\"runtime.rs\");\ninclude!(\"testing.rs\");\ninclude!(\"batch.rs\");\n";
// LLVM can omit bitcode because batches link without LTO. With Forge 0.2.3
// the same flag increases the number of object files and the size of the rlib.
fn runtime_command(forge: bool) -> Vec<String> {
    let mut command = vec![
        "rustc",
        "--edition=2021",
        "-Dwarnings",
        "--cfg",
        "unit_runtime",
    ];
    if !forge {
        command.push("-Cembed-bitcode=no");
    }
    command.extend(["--crate-type=rlib", "--crate-name", "unit_runtime"]);
    command.into_iter().map(String::from).collect()
}

// A group of batches shares a binary. macOS checks every new
// executable the first time that it runs, one at a time for the whole machine: about 0.2 s, more
// for a larger file. With a binary per batch, that check took most of a cold build. Each batch's
// `run` is a hard link to the binary of its group, which runs the batch named by its folder.
const BATCH_COMMAND: [&str; 5] = [
    "rustc",
    "--edition=2021",
    "-Dwarnings",
    "--crate-type=rlib",
    "--crate-name",
];
const LINK_COMMAND: [&str; 5] = [
    "rustc",
    "--edition=2021",
    "-Dwarnings",
    "-Cstrip=symbols",
    "--crate-name",
];
// Batches per binary: GROUP on average, at most GROUP_MAX.
const GROUP: u64 = 16;
const GROUP_MAX: usize = 32;

impl Build<'_> {
    fn prepare(suite: &Suite, output: &Path) -> Result<()> {
        fs::create_dir_all(output)?;
        // This binary's own runtime, the crate unit_runtime of every batch.
        fs::copy(suite.asset("unit/runtime.rs"), output.join("runtime.rs"))?;
        fs::copy(suite.asset("unit/batch.rs"), output.join("batch.rs"))?;
        fs::copy(suite.asset("unit/testing.rs"), output.join("testing.rs"))?;
        fs::write(output.join("unit_runtime.rs"), RUNTIME_ROOT)?;
        Ok(())
    }

    // Compile the runtime crate, or take it from the cache. Its key covers the sources and toolchain.
    // Its digest is in the key of every batch.
    fn runtime(&self, command: &[String]) -> Result<String> {
        Ok(self
            .compile(
                "unit_runtime",
                &self.output.join("unit_runtime.rs"),
                &self.runtime,
                command,
                &[],
                &[],
            )?
            .2)
    }

    // Compile a batch or take it from the cache, and check its PHP.
    fn one(&self, source: &Path, alone: bool) -> Result<Compiled> {
        let name = source
            .file_name()
            .and_then(|n| n.to_str())
            .context("batch name")?
            .to_string();
        let dest = self.output.join(&name);
        fs::create_dir_all(&dest)?;
        let mut manifest = read_json(&source.join("report.json"))?;
        for item in manifest["files"].as_array_mut().context("report files")? {
            let relative = item["path"].as_str().context("file path")?.to_string();
            let path = self
                .suite
                .root
                .join(&relative)
                .canonicalize()
                .with_context(|| format!("Missing test {relative}"))?;
            ensure!(
                path.starts_with(self.suite.root.join("tests"))
                    || self.suite.elsewhere.contains(&relative),
                "Unexpected test path {relative}"
            );
            ensure!(
                Some(digest(&path)?.as_str()) == item["sha256"].as_str(),
                "Stale translation of {relative}: translate the suite again"
            );
            item["path"] = json!(path);
        }
        for file in ["bindings.php", "strict.php"] {
            let _ = fs::remove_file(dest.join(file));
            if source.join(file).is_file() {
                fs::copy(source.join(file), dest.join(file))?;
            }
        }
        fs::copy(
            self.suite.asset("unit/adapter.php"),
            dest.join("adapter.php"),
        )?;
        let report = serde_json::to_vec(&manifest)?;
        let code = fs::read(source.join("tests.rs"))?;
        let same = |file: &str, new: &[u8]| fs::read(dest.join(file)).is_ok_and(|old| old == new);
        if !same("report.json", &report) || !same("tests.rs", &code) {
            // If this build fails, `suite run` would take the binary of other tests for this one's.
            let _ = fs::remove_file(dest.join("run"));
        }
        fs::write(dest.join("report.json"), report)?;
        fs::write(dest.join("tests.rs"), code)?;
        let source = dest.join("tests.rs");
        let inputs = [self.runtime_digest.as_str()];
        let command = |flags: [&str; 5], krate: &str| {
            flags
                .into_iter()
                .map(String::from)
                .chain([krate.to_owned()])
                .collect::<Vec<_>>()
        };
        let library_command = |krate: &str| {
            let mut command = command(BATCH_COMMAND, krate);
            // The group link consumes ordinary objects. Forge's archives use its own format.
            if !self.rustc.is_forge() {
                command.push("-Cembed-bitcode=no".into());
            }
            command
        };
        // A partial run has its own output directory (only-...), but may have exactly
        // the same source as a full run. Check both library keys before compiling directly.
        let mut krate = crate_name(&name);
        let artifacts = self.runtime.with_file_name(&name);
        fs::create_dir(&artifacts)?;
        let mut artifact = artifacts.join(format!("lib{krate}.rlib"));
        let mut cached = None;
        if alone && let Some(cache) = &self.cache {
            for candidate in std::iter::once(name.as_str()).chain(name.strip_prefix("only-")) {
                let id = crate_name(candidate);
                let key = self.compile_key(&source, &library_command(&id), &inputs)?;
                let library = artifacts.join(format!("lib{id}.rlib"));
                if let Some(sum) = reuse(&cache.join(&key[..32]), &key, &library) {
                    krate = id;
                    artifact = library;
                    cached = Some(sum);
                    break;
                }
            }
        }
        let standalone = alone && cached.is_none();
        let (hit, entry, sum) = if let Some(sum) = cached {
            (true, None, sum)
        } else {
            // Keep a directly linked executable private until the PHP passes its checks.
            let command = if standalone {
                artifact = artifacts.join("standalone");
                command(LINK_COMMAND, &krate)
            } else {
                library_command(&krate)
            };
            let mut runtime = std::ffi::OsString::from("unit_runtime=");
            runtime.push(&self.runtime);
            self.compile(
                &name,
                &source,
                &artifact,
                &command,
                &["--extern".into(), runtime],
                &inputs,
            )?
        };
        if !hit {
            for file in ["bindings.php", "strict.php"] {
                if dest.join(file).is_file() {
                    let check = Command::new("php")
                        .arg("-l")
                        .arg(dest.join(file))
                        .answer()?;
                    if !check.status.success() {
                        if let Some(entry) = &entry {
                            let _ = fs::remove_file(entry.join("stamp"));
                        }
                        bail!(
                            "Invalid PHP in {name}: {}",
                            String::from_utf8_lossy(&check.stdout).trim()
                        );
                    }
                }
            }
        }
        let cases = manifest["cases"].as_array().context("cases")?;
        let mut expected: Vec<String> = cases
            .iter()
            .chain(manifest["inactive"].as_array().into_iter().flatten())
            .filter_map(|c| c["rust"].as_str().map(String::from))
            .collect();
        expected.sort();
        Ok(Compiled {
            digest: sum,
            name,
            dest,
            krate,
            artifact,
            standalone,
            cases: cases.len(),
            expected,
            hit,
        })
    }

    // Give each batch a run binary, check its cases and only then publish it.
    fn link(&self, group: &[Compiled]) -> Result<bool> {
        let hit = if let [batch] = group
            && batch.standalone
        {
            let run = batch.dest.join("run");
            let _ = fs::remove_file(&run);
            fs::rename(&batch.artifact, &run)?;
            batch.hit
        } else {
            self.link_group(group)?
        };
        self.verify(group)?;
        Ok(hit)
    }

    fn link_group(&self, group: &[Compiled]) -> Result<bool> {
        // The order of the batches follows their durations, which change on every run: by name, the
        // same batches are the same binary, and the cache has it.
        let mut linked: Vec<&Compiled> = group.iter().collect();
        linked.sort_by(|a, b| a.name.cmp(&b.name));
        let first = linked[0];
        let mut main = String::from(
            "#![forbid(unsafe_code)]\n// The batches of this binary. Each runs as the `run` in its folder, a hard link to it.\nfn main() -> unit_runtime::Result<()> {\n    let exe = std::env::current_exe()?;\n    match exe.parent().and_then(|dir| dir.file_name()).and_then(|name| name.to_str()) {\n",
        );
        for batch in &linked {
            main.push_str(&format!(
                "        Some({:?}) => {}::main(),\n",
                batch.name, batch.krate
            ));
        }
        main.push_str("        other => Err(format!(\"No batch {other:?} in {}\", exe.display()).into()),\n    }\n}\n");
        let source = first.dest.join("main.rs");
        fs::write(&source, main)?;
        let binary = first.dest.join("run");
        let command: Vec<String> = LINK_COMMAND
            .into_iter()
            .chain(["batches"])
            .map(String::from)
            .collect();
        let mut unkeyed: Vec<std::ffi::OsString> = Vec::new();
        for (name, path) in std::iter::once(("unit_runtime", &self.runtime))
            .chain(linked.iter().map(|b| (b.krate.as_str(), &b.artifact)))
        {
            let mut arg = std::ffi::OsString::from(format!("{name}="));
            arg.push(path);
            unkeyed.extend(["--extern".into(), arg]);
        }
        let digests: Vec<&str> = std::iter::once(self.runtime_digest.as_str())
            .chain(linked.iter().map(|b| b.digest.as_str()))
            .collect();
        let label = if group.len() == 1 {
            first.name.clone()
        } else {
            format!("{} and {} more", first.name, group.len() - 1)
        };
        let (hit, _, _) = self.compile(&label, &source, &binary, &command, &unkeyed, &digests)?;
        for batch in &linked[1..] {
            link_or_copy(&binary, &batch.dest.join("run"))?;
        }
        Ok(hit)
    }

    fn verify(&self, group: &[Compiled]) -> Result<()> {
        for batch in group {
            let listing = Command::new(batch.dest.join("run"))
                .arg("--list")
                .answer()?;
            ensure!(
                listing.status.success(),
                "Cannot list the cases of {}",
                batch.name
            );
            let mut listed: Vec<String> = String::from_utf8(listing.stdout)?
                .lines()
                .filter_map(|l| l.strip_suffix(": test").map(String::from))
                .collect();
            listed.sort();
            ensure!(
                listed == batch.expected,
                "Case list mismatch in {}",
                batch.name
            );
            if let Some(ready) = &self.ready {
                // Publish only after hashes and the executable inventory match.
                fs::File::create_new(ready.join(format!("{}.ready", batch.name)))?;
            }
            if !batch.hit {
                println!("Compiled {}, {} cases", batch.name, batch.expected.len());
            }
        }
        Ok(())
    }

    fn compile_key(&self, source: &Path, command: &[String], inputs: &[&str]) -> Result<String> {
        let mut h = Sha256::new();
        h.update(&self.shared);
        h.update(serde_json::to_vec(command)?);
        h.update(digest(source)?.as_bytes());
        for input in inputs {
            h.update(input.as_bytes());
        }
        Ok(hex(&h.finalize()))
    }

    // The cache keeps one entry per compiled source, so branches that differ share it. `inputs`
    // are the digests of the compiled crates that the output contains.
    fn compile(
        &self,
        name: &str,
        source: &Path,
        binary: &Path,
        command: &[String],
        unkeyed: &[std::ffi::OsString],
        inputs: &[&str],
    ) -> Result<(bool, Option<PathBuf>, String)> {
        let key = self.compile_key(source, command, inputs)?;
        let entry = self.cache.as_ref().map(|cache| cache.join(&key[..32]));
        if let Some(entry) = &entry
            && let Some(sum) = reuse(entry, &key, binary)
        {
            return Ok((true, Some(entry.clone()), sum));
        }
        let _ = fs::remove_file(binary);
        // command[0] is "rustc" in the key; the compiler that runs is self.rustc, also in the key.
        let done = self
            .rustc
            .command()
            .args(&command[1..])
            .args(unkeyed)
            .arg(source)
            .arg("-o")
            .arg(binary)
            .stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::piped())
            .launch()?
            .wait_with_output()?;
        std::io::stderr().write_all(&done.stderr)?;
        if !done.status.success() {
            let files = rejected(source, &String::from_utf8_lossy(&done.stderr));
            ensure!(
                files.is_empty(),
                "The Rust of these tests does not compile, which is an error of the translator:\n- {}\nRun these files with Pest until the translation is fixed.",
                files.join("\n- ")
            );
            bail!("rustc failed for batch {name}{}", self.rustc.advice());
        }
        let sum = digest(binary)?;
        // The build has what it compiled: without its entry, only the next one compiles it again.
        if let Some(entry) = &entry
            && let Err(error) = publish(binary, entry, &format!("{key} {sum}\n"))
        {
            eprintln!("{name} is not in the cache: {error:#}");
        }
        Ok((false, entry, sum))
    }
}

// The test files whose module in tests.rs the errors of rustc point at.
fn rejected(source: &Path, errors: &str) -> Vec<String> {
    let place = format!("--> {}:", source.display());
    let lines: Vec<usize> = errors
        .lines()
        .filter_map(|line| line.trim().strip_prefix(&place)?.split(':').next())
        .filter_map(|line| line.parse().ok())
        .collect();
    let Ok(code) = fs::read_to_string(source) else {
        return Vec::new();
    };
    let report = source
        .parent()
        .and_then(|batch| read_json(&batch.join("report.json")).ok())
        .unwrap_or_default();
    let mut found = BTreeSet::new();
    let mut file = None;
    for (at, line) in code.lines().enumerate() {
        if let Some(index) = line
            .strip_prefix("mod f")
            .and_then(|rest| rest.strip_suffix(" {"))
        {
            file = index
                .parse::<usize>()
                .ok()
                .and_then(|index| report["files"][index]["path"].as_str());
        }
        if lines.contains(&(at + 1))
            && let Some(file) = file
        {
            found.insert(file.to_string());
        }
    }
    found.into_iter().collect()
}

// `to` as a link to `from`, or as a copy where the disk has no links.
fn link_or_copy(from: &Path, to: &Path) -> Result<()> {
    let _ = fs::remove_file(to);
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

// The library of a cache entry. An executable is `run`, as it is: macOS checks each new one.
const COMPRESSED: &str = "run.gz";

// Other runs can write the same entry, and remove it, at the same time. So its file is made out
// of it, with a name of its own, and only then takes its place.
pub(crate) fn publish(binary: &Path, entry: &Path, stamp: &str) -> Result<()> {
    let cache = entry.parent().context("cache of an entry")?;
    fs::create_dir_all(cache)?;
    let stage = tempfile::Builder::new()
        .prefix(".stage-")
        .tempfile_in(cache)?
        .into_temp_path();
    // Only the link of a binary reads a library, which is a third of its size compressed.
    let name = if binary.extension().is_some_and(|kind| kind == "rlib") {
        compress(binary, &stage)?;
        COMPRESSED
    } else {
        link_or_copy(binary, &stage)?;
        "run"
    };
    fs::create_dir_all(entry)?;
    fs::rename(&stage, entry.join(name))?;
    fs::write(entry.join("stamp"), stamp)?;
    Ok(())
}

fn compress(from: &Path, to: &Path) -> Result<()> {
    let mut file =
        flate2::write::GzEncoder::new(fs::File::create(to)?, flate2::Compression::fast());
    file.write_all(&fs::read(from)?)?;
    file.finish()?;
    Ok(())
}

fn decompress(from: &Path, to: &Path) -> Result<()> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(fs::File::open(from)?).read_to_end(&mut bytes)?;
    fs::write(to, bytes)?;
    Ok(())
}

// Put the artifact of a cache entry in `binary` and give its digest. Without a whole entry
// there is none, also when the pruning of another run removes it meanwhile: it compiles again.
pub(crate) fn reuse(entry: &Path, key: &str, binary: &Path) -> Option<String> {
    let stamp = fs::read_to_string(entry.join("stamp")).ok()?;
    let saved: Vec<&str> = stamp.split_whitespace().collect();
    if saved.len() != 2 || saved[0] != key {
        return None;
    }
    // The versions that did not compress the libraries left them in `run`, and an entry can have both.
    let taken = [COMPRESSED, "run"].into_iter().any(|name| {
        let artifact = entry.join(name);
        if !artifact.is_file() || artifact.is_symlink() {
            return false;
        }
        let _ = fs::remove_file(binary);
        // Keep the inode when possible: macOS repeats first-launch checks on copies.
        let put = if name == COMPRESSED {
            decompress(&artifact, binary)
        } else {
            link_or_copy(&artifact, binary)
        };
        // A concurrent publisher can replace the cache entry between checking it
        // and taking it. Check the bytes that this build actually took.
        put.is_ok() && digest(binary).is_ok_and(|sum| sum == saved[1])
    });
    if !taken {
        return None;
    }
    // A used entry stays: prune_cache removes the ones used least recently.
    let _ = fs::File::options()
        .append(true)
        .open(entry.join("stamp"))
        .and_then(|f| f.set_modified(std::time::SystemTime::now()));
    Some(saved[1].to_string())
}

struct BuildQueue {
    path: PathBuf,
    start_php: Option<std::sync::mpsc::Sender<()>>,
}

fn build(
    suite: &Suite,
    output: &Path,
    jobs: usize,
    cache: Option<PathBuf>,
    queue: Option<BuildQueue>,
    order: Option<Vec<usize>>,
) -> Result<()> {
    let (ready, start_php) = match queue {
        Some(queue) => (Some(queue.path), queue.start_php),
        None => (None, None),
    };
    let run_started = std::time::SystemTime::now();
    let manifests: Vec<Value> = suite
        .batches
        .iter()
        .map(|b| read_json(&b.join("report.json")))
        .collect::<Result<_>>()?;
    let mut files: Vec<&str> = manifests
        .iter()
        .flat_map(|m| m["files"].as_array().into_iter().flatten())
        .filter_map(|f| f["path"].as_str())
        .collect();
    let total_files = files.len();
    files.sort_unstable();
    files.dedup();
    ensure!(
        files.len() == total_files,
        "A test file appears in two batches"
    );
    let cases: usize = manifests
        .iter()
        .map(|m| m["cases"].as_array().map_or(0, Vec::len))
        .sum();
    report_line(&format!(
        "Inventory: {} test files, {cases} active cases in {} batches.",
        files.len(),
        suite.batches.len()
    ));
    // The largest batches first, so the last worker is busy for less time; a
    // pipelined run builds in the order the runner will claim them.
    let order: Vec<usize> = match order {
        Some(order) => order,
        None => {
            let mut sized: Vec<(u64, usize)> = suite
                .batches
                .iter()
                .enumerate()
                .map(|(i, b)| (fs::metadata(b.join("tests.rs")).map_or(0, |m| m.len()), i))
                .collect();
            sized.sort_by(|a, b| b.cmp(a));
            sized.into_iter().map(|(_, i)| i).collect()
        }
    };
    let names: Vec<String> = suite
        .batches
        .iter()
        .map(|b| {
            b.file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_string()
        })
        .collect();
    let groups = groups(&names, &order);
    // With one group, no case can run until its libraries are linked. On a
    // fresh SQLite build, boot PHP as the last batch finishes and the
    // linker starts. The runtime and the parallel wave compile alone.
    let defer_php = start_php.is_some()
        && groups.len() == 1
        && groups[0].len() > 1
        && !in_output(&suite.batches[groups[0][0]], output)
            .join("run")
            .is_file();
    if !defer_php && let Some(start) = &start_php {
        let _ = start.send(());
    }
    // The caller has staged the runtime before any concurrent PHP work.
    let rustc = codegen::Rustc::select(&suite.config.codegen)?;
    report_line(&format!("Compiling with {}.", rustc.name()));
    let mut shared = rustc.describe.clone();
    shared.extend(digest(&output.join("runtime.rs"))?.bytes());
    shared.extend(digest(&output.join("batch.rs"))?.bytes());
    shared.extend(digest(&output.join("testing.rs"))?.bytes());
    // A batch binary contains the runtime crate, so its key covers how that crate is built.
    shared.extend(RUNTIME_ROOT.bytes());
    let command = runtime_command(rustc.is_forge());
    shared.extend(serde_json::to_vec(&command)?);
    // Keep the runtime and batch libraries (including Forge sidecars) through the
    // last link. Dropping this directory also cleans up failed builds. The cache
    // owns independent links or copies and keys the inputs, not these paths.
    let artifacts = tempfile::tempdir_in(output)?;
    let runtime = artifacts.path().join("libunit_runtime.rlib");
    let mut builder = Build {
        suite,
        output: output.to_path_buf(),
        cache,
        shared,
        ready: ready.clone(),
        runtime,
        runtime_digest: String::new(),
        rustc,
    };
    match builder.runtime(&command) {
        Ok(sum) => builder.runtime_digest = sum,
        Err(error) => {
            if let Some(ready) = &ready {
                let _ = fs::File::create(ready.join("build.failed"));
            }
            return Err(error.context("Cannot compile the runtime crate of the batches"));
        }
    }
    let builder = builder;
    let work: Vec<(usize, usize)> = groups
        .iter()
        .enumerate()
        .flat_map(|(g, members)| members.iter().map(move |&i| (g, i)))
        .collect();
    let left: Vec<AtomicUsize> = groups
        .iter()
        .map(|members| AtomicUsize::new(members.len()))
        .collect();
    let compiled: Vec<Mutex<Option<Compiled>>> =
        suite.batches.iter().map(|_| Mutex::new(None)).collect();
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let linked = Mutex::new(Vec::new());
    let started = Instant::now();
    let outcome = std::thread::scope(|scope| -> Result<()> {
        let workers: Vec<_> = (0..jobs.max(1))
            .map(|_| {
                scope.spawn(|| -> Result<()> {
                    loop {
                        let at = next.fetch_add(1, Ordering::SeqCst);
                        let Some(&(group, index)) = work.get(at) else {
                            return Ok(());
                        };
                        // The last batch of a group to compile links the group's binary.
                        let alone = groups[group].len() == 1;
                        let result = builder.one(&suite.batches[index], alone).and_then(|batch| {
                            results.lock().unwrap().push((batch.cases, batch.hit));
                            *compiled[index].lock().unwrap() = Some(batch);
                            let unfinished = left[group].fetch_sub(1, Ordering::SeqCst);
                            if defer_php
                                && unfinished == 2
                                && let Some(start) = &start_php
                            {
                                let _ = start.send(());
                            }
                            if unfinished > 1 {
                                return Ok(());
                            }
                            let members: Vec<Compiled> = groups[group]
                                .iter()
                                .map(|&i| {
                                    compiled[i]
                                        .lock()
                                        .unwrap()
                                        .take()
                                        .context("batch of a group")
                                })
                                .collect::<Result<_>>()?;
                            linked.lock().unwrap().push(builder.link(&members)?);
                            Ok(())
                        });
                        if result.is_err() {
                            // Stop handing out work; the error surfaces below.
                            next.store(work.len(), Ordering::SeqCst);
                        }
                        result?;
                    }
                })
            })
            .collect();
        for worker in workers {
            worker
                .join()
                .map_err(|_| anyhow::anyhow!("A build thread panicked"))??;
        }
        Ok(())
    });
    if outcome.is_err()
        && let Some(ready) = &ready
    {
        let _ = fs::File::create(ready.join("build.failed"));
    }
    outcome?;
    if let Some(cache) = &builder.cache {
        prune_cache(cache, run_started, max_cache_size());
    }
    let results = results.into_inner().unwrap();
    let linked = linked.into_inner().unwrap();
    let total: usize = results.iter().map(|(n, _)| n).sum();
    let hits = results.iter().filter(|(_, hit)| *hit).count();
    ensure!(
        total == cases && linked.len() == groups.len(),
        "Incomplete inventory: {total} of {cases} cases"
    );
    report_line(&format!(
        "Reused {hits}/{} batches and {}/{} binaries, compiled {} in {:.1} s. Verified {total} active cases.",
        suite.batches.len(),
        linked.iter().filter(|hit| **hit).count(),
        groups.len(),
        suite.batches.len() - hits,
        started.elapsed().as_secs_f64()
    ));
    Ok(())
}

// The batches by name, cut into groups where the hash of a name says so: a batch that comes or
// goes changes only its own group, and the cache keeps the binaries of the others. Each group
// lists its batches in `order`, and the groups go by their first batch in it.
fn groups(names: &[String], order: &[usize]) -> Vec<Vec<usize>> {
    let mut position = vec![usize::MAX; names.len()];
    for (at, &index) in order.iter().enumerate() {
        position[index] = at;
    }
    let mut sorted = order.to_vec();
    sorted.sort_by(|&a, &b| names[a].cmp(&names[b]));
    let mut groups = Vec::new();
    let mut current = Vec::new();
    for index in sorted {
        current.push(index);
        if u64::from(Sha256::digest(names[index].as_bytes())[0]) % GROUP == 0
            || current.len() == GROUP_MAX
        {
            groups.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        groups.push(current);
    }
    for group in &mut groups {
        group.sort_by_key(|&index| position[index]);
    }
    groups.sort_by_key(|group| position[group[0]]);
    groups
}

// A crate name of the batch: Rust's lints want lower case, and the hash keeps two names apart
// that differ only in case or punctuation. Nor do they want two underscores together, as `only--1`
// would give: a partial run of a test directly in tests/.
fn crate_name(batch: &str) -> String {
    let words: Vec<String> = batch
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_ascii_lowercase)
        .collect();
    let clean = words.join("_");
    format!(
        "batch_{clean}_{}",
        &hex(&Sha256::digest(batch.as_bytes()))[..8]
    )
}

fn is_digest(name: &str, length: usize) -> bool {
    name.len() == length && name.bytes().all(|b| b.is_ascii_hexdigit())
}

// Remove the entries no run has used for two weeks. What has no name of ours stays: the user chose the folder. Then,
// while the cache is larger than its limit, the entries used least recently, except the ones
// this run used (since `run_started`). The laravel_tia builds go after two weeks unused.
fn prune_cache(cache: &Path, run_started: std::time::SystemTime, max: u64) {
    let limit = std::time::Duration::from_secs(14 * 24 * 3600);
    let used = |path: &Path| fs::metadata(path).and_then(|m| m.modified()).ok();
    let stale = |at: Option<std::time::SystemTime>| {
        at.is_none_or(|at| at.elapsed().is_ok_and(|age| age > limit))
    };
    let Ok(entries) = fs::read_dir(cache) else {
        return;
    };
    let mut kept = Vec::new();
    let mut freed = 0;
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let path = entry.path();
        // The laravel_tia extension's builds, one per PHP build; tia_extension marks the one it uses.
        if name == "tia" {
            for build in fs::read_dir(&path).into_iter().flatten().flatten() {
                if !is_digest(&build.file_name().to_string_lossy(), 16) {
                    continue;
                }
                if build.path().is_dir()
                    && stale(used(&build.path().join("used")).or_else(|| used(&build.path())))
                {
                    freed += size(&build.path());
                    let _ = fs::remove_dir_all(build.path());
                } else {
                    kept.push((used(&build.path().join("used")), size(&build.path()), None));
                }
            }
            continue;
        }
        let keyed = is_digest(&name, 32);
        let stamp = used(&path.join("stamp"));
        // A run that is still writing its entry has no stamp yet.
        let writing = stamp.is_none();
        if !path.is_dir() || !keyed || writing {
            // What a run that was killed had not put in its entry.
            if name.starts_with(".stage-") && path.is_file() && stale(used(&path)) {
                freed += size(&path);
                let _ = fs::remove_file(&path);
            }
            continue;
        }
        if stale(stamp) {
            freed += size(&path);
            let _ = fs::remove_dir_all(&path);
        } else {
            kept.push((stamp, size(&path), Some(path)));
        }
    }
    let mut total: u64 = kept.iter().map(|(_, bytes, _)| bytes).sum();
    if max > 0 && total > max {
        kept.sort_by_key(|(at, _, _)| *at);
        for (at, bytes, path) in kept {
            if total <= max {
                break;
            }
            let Some(path) = path else { continue };
            if at.is_some_and(|at| at >= run_started) {
                continue;
            }
            if fs::remove_dir_all(&path).is_ok() {
                total -= bytes;
                freed += bytes;
            }
        }
    }
    if freed > 0 {
        println!(
            "Cache: freed {:.1} GB, {:.1} GB kept in {}",
            freed as f64 / 1e9,
            total as f64 / 1e9,
            cache.display()
        );
    }
}

// The cache's size limit: LARAVEL_TESTING_CACHE_MAX_SIZE in bytes or with a K, M, G or T suffix
// (powers of 1024), 0 for none. 20G by default.
fn max_cache_size() -> u64 {
    std::env::var("LARAVEL_TESTING_CACHE_MAX_SIZE")
        .ok()
        .and_then(|value| parse_size(&value))
        .unwrap_or(20 << 30)
}

fn parse_size(value: &str) -> Option<u64> {
    let value = value.trim();
    let (number, shift) = match value.chars().last()?.to_ascii_uppercase() {
        'K' => (&value[..value.len() - 1], 10),
        'M' => (&value[..value.len() - 1], 20),
        'G' => (&value[..value.len() - 1], 30),
        'T' => (&value[..value.len() - 1], 40),
        _ => (value, 0),
    };
    number.trim().parse::<u64>().ok()?.checked_mul(1 << shift)
}

// The bytes of the files under `path`, without following links.
fn size(path: &Path) -> u64 {
    let Ok(meta) = fs::symlink_metadata(path) else {
        return 0;
    };
    if !meta.is_dir() {
        return meta.len();
    }
    fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| size(&entry.path()))
        .sum()
}

// --- run -------------------------------------------------------------------

/// Names of cases, by test file.
type Cases = BTreeMap<String, BTreeSet<String>>;

/// The cases that `--failed` runs: the ones that failed, until they pass, and the ones that a broken
/// run did not reach, until they pass or are skipped. A file under `not_run` is of the second kind.
#[derive(Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
struct Owed {
    #[serde(default)]
    not_run: Cases,
    #[serde(flatten)]
    failed: Cases,
}

/// What a run says of the cases it was asked for.
#[derive(Default)]
struct Ran {
    /// The files of the batches that a pool took.
    files: BTreeSet<String>,
    passed: Cases,
    skipped: Cases,
    owed: Owed,
    /// How long each case that did not fail took.
    times: Timings,
    /// How many cases no pool took, or were left when their batch ended.
    unreached: usize,
}

// The cases that the files in `only` owe.
fn read_owed(path: &Path, root: &Path, only: &[String]) -> Result<Cases> {
    ensure!(
        path.is_file(),
        "No run has kept its failed cases yet: run suite test without --failed"
    );
    let owed: Owed = load(path).with_context(|| start_over(path))?;
    let mut cases = owed.failed;
    for (file, names) in owed.not_run {
        cases.entry(file).or_default().extend(names);
    }
    cases.retain(|file, _| source::selected(only, file) && root.join(file).is_file());
    Ok(cases)
}

fn start_over(path: &Path) -> String {
    format!(
        "Cannot read the failed cases. Delete {} to start over",
        path.display()
    )
}

// The files to run for the owed cases, and the only cases to run of each. A case that its file no
// longer has can have another name now: the whole file runs. A case that phpunit.xml excludes now
// does not run, but is still owed if its group comes back.
fn to_run(
    owed: Cases,
    manifest: &BTreeMap<String, Value>,
    excluded: &BTreeMap<String, Vec<String>>,
) -> (Vec<String>, Cases) {
    let (mut files, mut cases) = (Vec::new(), Cases::new());
    for (file, mut names) in owed {
        let left_out = excluded.get(&file).map_or(&[][..], Vec::as_slice);
        names.retain(|name| !source::excluded_case(name, left_out));
        if names.is_empty() {
            continue;
        }
        if names.is_subset(&manifest_cases(manifest, &file)) {
            cases.insert(file.clone(), names);
        } else if let Some(row) = manifest.get(&file)
            && !left_out.is_empty()
            && !source::leave_out(&mut row.clone(), left_out)
        {
            continue;
        }
        files.push(file);
    }
    (files, cases)
}

fn manifest_cases(manifest: &BTreeMap<String, Value>, file: &str) -> BTreeSet<String> {
    manifest
        .get(file)
        .and_then(|row| row["cases"].as_array())
        .into_iter()
        .flatten()
        .filter_map(|case| case[1].as_str().map(str::to_string))
        .collect()
}

// The owed cases after a run. The ones of files it did not run stay as they were.
fn settle(mut owed: Owed, ran: &Ran, root: &Path, manifest: &BTreeMap<String, Value>) -> Owed {
    let has = |cases: &Cases, file: &str, name: &str| {
        cases.get(file).is_some_and(|names| names.contains(name))
    };
    for file in &ran.files {
        let known = manifest_cases(manifest, file);
        for cases in [&mut owed.failed, &mut owed.not_run] {
            if let Some(names) = cases.get_mut(file) {
                names.retain(|name| known.contains(name) && !has(&ran.passed, file, name));
            }
        }
        if let Some(names) = owed.not_run.get_mut(file) {
            names.retain(|name| !has(&ran.skipped, file, name));
        }
    }
    for (cases, new) in [
        (&mut owed.failed, &ran.owed.failed),
        (&mut owed.not_run, &ran.owed.not_run),
    ] {
        for (file, names) in new {
            let owed = cases.entry(file.clone()).or_default();
            owed.extend(names.iter().cloned());
        }
    }
    // A case that failed is owed as such, also when it did not run later.
    for (file, names) in &mut owed.not_run {
        names.retain(|name| !has(&owed.failed, file, name));
    }
    for cases in [&mut owed.failed, &mut owed.not_run] {
        cases.retain(|file, names| !names.is_empty() && root.join(file).is_file());
    }
    owed
}

// The file with this end after its whole name.
fn beside(path: &Path, end: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(end);
    name.into()
}

// Replace a JSON file that several runs write: each one applies its change to what the last one
// left, one at a time. The lock is the file `<path>.lock`, which stays. When the change fails the
// file stays as it was.
fn replace<T: serde::Serialize>(path: &Path, change: impl FnOnce() -> Result<T>) -> Result<()> {
    let lock = beside(path, ".lock");
    let lock =
        fs::File::create(&lock).with_context(|| format!("Cannot write {}", lock.display()))?;
    lock.lock()
        .with_context(|| format!("Cannot lock {}", path.display()))?;
    let stage = beside(path, ".tmp");
    fs::write(&stage, serde_json::to_vec(&change()?)?)?;
    fs::rename(stage, path)?;
    Ok(())
}

// What a JSON file has; the default when it does not exist.
fn load<T: Default + serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    if !path
        .try_exists()
        .with_context(|| format!("Cannot read {}", path.display()))?
    {
        return Ok(T::default());
    }
    serde_json::from_value(read_json(path)?).with_context(|| format!("Invalid {}", path.display()))
}

/// Milliseconds of each case, by test file and name.
type Timings = BTreeMap<String, BTreeMap<String, u64>>;

// A profile that cannot be read, or of the versions that kept one row per batch, is started over.
fn read_timings(path: Option<&Path>) -> Timings {
    path.map_or(Ok(Timings::new()), load).unwrap_or_else(|_| {
        println!("::warning::Ignoring a timing profile that is unreadable or of another version");
        Timings::new()
    })
}

// The milliseconds of a batch's cases, in its order, and how many of them the profile knows. A case
// it does not know counts as the longest of the batch, so it starts early.
fn case_millis(history: &Timings, report: &Value) -> Option<(Vec<u64>, usize)> {
    let known: Vec<Option<u64>> = cases(report)
        .map(|(file, name, _)| history.get(file)?.get(name).copied())
        .collect();
    let longest = known.iter().flatten().copied().max()?;
    let count = known.iter().flatten().count();
    let millis = known.into_iter().map(|ms| ms.unwrap_or(longest));
    Some((millis.collect(), count))
}

// How many cases a batch has and the milliseconds they take, as far as the profile knows them.
fn case_work(history: &Timings, report: &Value) -> (usize, u64) {
    cases(report).fold((0, 0), |(count, millis), (file, name, _)| {
        let known = history.get(file).and_then(|times| times.get(name));
        (count + 1, millis + known.copied().unwrap_or(UNKNOWN_MILLIS))
    })
}

// The test file, the name and the Rust name of each case in a batch's report.json.
fn cases(report: &Value) -> impl Iterator<Item = (&str, &str, &str)> {
    report["cases"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|case| {
            let file = &report["files"][case["file"].as_u64().unwrap_or(u64::MAX) as usize];
            (
                file["path"].as_str().unwrap_or("?"),
                case["name"].as_str().unwrap_or("?"),
                case["rust"].as_str().unwrap_or("?"),
            )
        })
}

// The durations of this run over those of the previous ones, for the tests that still exist. A
// skipped case ends at once: its time counts only while no other is known.
fn learn(
    history: Timings,
    learned: Timings,
    skipped: &Cases,
    manifest: &BTreeMap<String, Value>,
) -> Timings {
    let mut profile = history;
    for (file, times) in learned {
        let skipped = skipped.get(&file);
        let known = profile.entry(file).or_default();
        for (name, ms) in times {
            if skipped.is_some_and(|names| names.contains(&name)) {
                known.entry(name).or_insert(ms);
            } else {
                known.insert(name, ms);
            }
        }
    }
    profile.retain(|file, times| {
        let names = manifest_cases(manifest, file);
        times.retain(|name, _| names.contains(name));
        !times.is_empty()
    });
    profile
}

// Long batches start first. A batch none of whose cases has a duration runs before them, its cases
// in the original order. Also returns how many cases have a duration.
fn plan(
    suite: &Suite,
    history: &Timings,
    width: usize,
) -> Result<(Vec<usize>, BTreeMap<String, String>, usize)> {
    let mut estimates = Vec::new();
    let mut priorities = BTreeMap::new();
    let mut covered = 0;
    for (index, batch) in suite.batches.iter().enumerate() {
        match case_millis(history, &read_json(&batch.join("report.json"))?) {
            None => estimates.push((
                0u8,
                Reverse(fs::metadata(batch.join("tests.rs")).map_or(0, |m| m.len())),
                index,
            )),
            Some((times, known)) => {
                covered += known;
                let mut slots: BinaryHeap<Reverse<u64>> =
                    (0..width.max(1)).map(|_| Reverse(0)).collect();
                let mut sorted = times.clone();
                sorted.sort_unstable_by(|a, b| b.cmp(a));
                for ms in sorted {
                    let Reverse(least) = slots.pop().unwrap();
                    slots.push(Reverse(least + ms));
                }
                let longest = slots.into_iter().map(|Reverse(v)| v).max().unwrap_or(0);
                estimates.push((1, Reverse(longest), index));
                priorities.insert(
                    index.to_string(),
                    times
                        .iter()
                        .map(u64::to_string)
                        .collect::<Vec<_>>()
                        .join(","),
                );
            }
        }
    }
    estimates.sort();
    Ok((
        estimates.into_iter().map(|(_, _, i)| i).collect(),
        priorities,
        covered,
    ))
}

#[derive(Default)]
struct Outcome {
    truncated: bool,
    passed: usize,
    // Batch index and case.
    failed: Vec<(usize, String)>,
    skipped: usize,
    // Per batch index: case -> milliseconds, from PASS and SKIP lines.
    times: BTreeMap<usize, BTreeMap<String, u64>>,
    // The same of the FAIL lines, apart: how long a case took to fail says nothing of the next run.
    failed_times: BTreeMap<usize, BTreeMap<String, u64>>,
    // Per batch index: the cases of the SKIP lines.
    skips: BTreeMap<usize, BTreeSet<String>>,
    // Batch index and case: the file and line of the generated Rust where it failed.
    places: BTreeMap<(usize, String), (PathBuf, usize)>,
}

impl Outcome {
    // Consume each planned identity at most once, regardless of its verdict. Missing
    // cases still go to remember() so that --failed can pick them up.
    fn check(&self, mut pending: Vec<BTreeMap<String, (String, String)>>) -> Result<bool> {
        let finished = self
            .times
            .iter()
            .flat_map(|(&batch, times)| times.keys().map(move |case| (batch, case)));
        for (batch, case) in finished.chain(self.failed.iter().map(|(i, case)| (*i, case))) {
            ensure!(
                pending
                    .get_mut(batch)
                    .and_then(|names| names.remove(case))
                    .is_some(),
                "Unexpected or repeated result for {case} in batch {batch}"
            );
        }
        Ok(!self.truncated && pending.iter().all(BTreeMap::is_empty))
    }

    fn passed_case(&self, batch: usize, case: &str) -> bool {
        let skipped = self.skips.get(&batch).is_some_and(|c| c.contains(case));
        !skipped && self.times.get(&batch).is_some_and(|c| c.contains_key(case))
    }
}

// The batches whose PHP ended with an error that no failed case explains.
fn broken_batches(batches: &[PathBuf], queue: &Path, outcome: &Outcome) -> Vec<String> {
    let name = |batch: &PathBuf| batch.file_name().map(|n| n.to_string_lossy().into_owned());
    batches
        .iter()
        .enumerate()
        .filter(|(index, _)| queue.join(format!("{index}.time.broken")).is_file())
        .filter(|(index, _)| !outcome.failed.iter().any(|(failed, _)| failed == index))
        .filter_map(|(_, batch)| name(batch))
        .collect()
}

// No pool needs to append to another pool's file. The queue belongs to this run,
// and the batch index comes from the plan, never from application output.
fn read_results(queue: &Path, batches: usize) -> Result<Outcome> {
    let mut outcome = Outcome::default();
    for index in 0..batches {
        let path = queue.join(format!("{index}.results"));
        let records = match fs::read(&path) {
            Ok(records) => records,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                if queue.join(format!("{index}.time")).is_file() {
                    report_line(&format!(
                        "Batch {index} wrote no results. Rebuild the suite with this runner."
                    ));
                }
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        for line in records.split_inclusive(|&byte| byte == b'\n') {
            // A killed writer can leave even a UTF-8 character unfinished. Keep
            // earlier results for --failed, but never retry or accept this run.
            let Some(line) = line.strip_suffix(b"\n") else {
                report_line(&format!("Truncated case result in batch {index}"));
                outcome.truncated = true;
                break;
            };
            let line = std::str::from_utf8(line)?;
            let (result, at) = line
                .split_once('\t')
                .map_or((line, None), |(r, at)| (r, Some(at)));
            let mut fields = result.split(' ');
            let (Some(state), Some(case), Some(seconds), None) =
                (fields.next(), fields.next(), fields.next(), fields.next())
            else {
                bail!("Invalid case result in batch {index}");
            };
            let seconds = seconds.parse::<f64>()?;
            ensure!(
                seconds.is_finite() && seconds >= 0.0,
                "Invalid duration for {case}"
            );
            let ms = (seconds * 1000.0).round() as u64;
            let times = match state {
                "PASS" if at.is_none() => {
                    outcome.passed += 1;
                    &mut outcome.times
                }
                "SKIP" if at.is_none() => {
                    outcome.skipped += 1;
                    outcome.skips.entry(index).or_default().insert(case.into());
                    &mut outcome.times
                }
                "FAIL" => {
                    let key = (index, case.to_string());
                    if let Some(at) = at {
                        outcome.places.insert(
                            key.clone(),
                            failed_at(at).context("Invalid failure location")?,
                        );
                    }
                    outcome.failed.push(key);
                    &mut outcome.failed_times
                }
                _ => bail!("Invalid verdict for {case} in batch {index}"),
            };
            ensure!(
                times
                    .entry(index)
                    .or_default()
                    .insert(case.into(), ms)
                    .is_none(),
                "Duplicated case {case} in batch {index}"
            );
        }
    }
    Ok(outcome)
}

// What became of each case of the batches.
fn sort_cases(suite: &Suite, queue: &Path, outcome: &Outcome) -> Result<Ran> {
    let mut ran = Ran::default();
    for (index, batch) in suite.batches.iter().enumerate() {
        let report = read_json(&batch.join("report.json"))?;
        if queue.join(index.to_string()).is_dir() {
            let files = report["files"].as_array().into_iter().flatten();
            ran.files
                .extend(files.filter_map(|file| file["path"].as_str().map(str::to_string)));
        }
        let times = outcome.times.get(&index);
        let skips = outcome.skips.get(&index);
        let failed: BTreeSet<&str> = outcome
            .failed
            .iter()
            .filter(|(of, _)| *of == index)
            .map(|(_, rust)| rust.as_str())
            .collect();
        for (file, name, rust) in cases(&report) {
            let ms = times.and_then(|times| times.get(rust));
            if let Some(ms) = ms {
                let times = ran.times.entry(file.into()).or_default();
                times.insert(name.into(), *ms);
            }
            let list = if failed.contains(rust) {
                &mut ran.owed.failed
            } else if skips.is_some_and(|skips| skips.contains(rust)) {
                &mut ran.skipped
            } else if ms.is_some() {
                &mut ran.passed
            } else {
                ran.unreached += 1;
                &mut ran.owed.not_run
            };
            list.entry(file.into()).or_default().insert(name.into());
        }
    }
    Ok(ran)
}

// Keep what the next run needs: the cases that this one leaves owed, and the durations.
fn remember(suite: &Suite, o: &Options, ran: &Ran) -> Result<()> {
    if o.failures.is_none() && o.timings.is_none() {
        return Ok(());
    }
    let manifest = source::read_manifest(&suite.tests)?;
    // Neither file waits for the other: an error of one does not lose the other.
    let kept = o.failures.as_ref().map_or(Ok(()), |path| {
        replace(path, || {
            let owed = load(path).with_context(|| start_over(path))?;
            Ok(settle(owed, ran, &suite.root, &manifest))
        })
    });
    if o.failures.is_some() && kept.is_ok() && ran.unreached > 0 {
        println!(
            "Cases that did not run: {}. suite test --failed runs them too",
            ran.unreached
        );
    }
    let timings = o.timings.as_ref().filter(|_| !o.fixed_timings);
    let timed = timings.map_or(Ok(()), |path| {
        replace(path, || {
            let history = load(path).unwrap_or_default();
            Ok(learn(history, ran.times.clone(), &ran.skipped, &manifest))
        })
    });
    kept.and(timed)
}

// `AT <file>:<line>`, which a batch writes after the FAIL line of a case.
fn failed_at(line: &str) -> Option<(PathBuf, usize)> {
    let (file, number) = line.strip_prefix("AT ")?.rsplit_once(':')?;
    Some((file.into(), number.parse().ok()?))
}

// The line of the test file, and its PHP, that a line of the generated Rust comes from: the
// translator writes `// L11: expect($total)->toBe(4);` above each step, and above each test
// `// it adds (SumTest.php:9)`. The other functions, such as the setup, have neither.
fn php_place(rust: &str, line: usize, file: &str) -> Option<(usize, String)> {
    let own = format!("({}:", file.rsplit('/').next()?);
    let mut step = None;
    let mut step_indent = usize::MAX;
    let mut started = false;
    let above: Vec<&str> = rust.lines().take(line).collect();
    for raw in above.into_iter().rev() {
        let text = raw.trim_start();
        let indent = raw.len() - text.len();
        let text = text.trim_end();
        let comment = text.strip_prefix("// ");
        if let Some((name, end)) = comment.and_then(|text| text.split_once(&own)) {
            let number = end.strip_suffix(')')?.parse().ok()?;
            return Some(step.unwrap_or((number, name.trim().to_string())));
        } else if started && !text.starts_with("#[") {
            // The function that has the line is not a test.
            return None;
        } else if indent < step_indent && (text.starts_with("fn ") || text.starts_with("pub fn ")) {
            // A shared beforeEach has no case header of its own.
            if text.starts_with("fn setup_") && step.is_some() {
                return step;
            }
            // A method inside php_class! can precede the failed step in the same test.
            started = true;
        } else if step.is_none()
            && let Some((number, php)) = comment
                .and_then(|text| text.strip_prefix('L'))
                .and_then(|text| text.split_once(": "))
            && let Ok(number) = number.parse()
        {
            step_indent = indent;
            step = Some((number, php.to_string()));
        }
    }
    None
}

// Where a case of this test file failed, as people read it. `batch`: the folder of its batch in the
// output of this run. The path is the one that its library was compiled with, which the cache can
// have from another output with the same source.
fn shown_place(place: &(PathBuf, usize), file: &str, batch: &Path) -> String {
    let (compiled, number) = place;
    let tests = Path::new(batch.file_name().unwrap_or_default()).join("tests.rs");
    let own = if compiled.ends_with(tests) {
        batch.join("tests.rs")
    } else {
        // The runtime, beside the batches.
        batch.with_file_name(compiled.file_name().unwrap_or_default())
    };
    let path = if own.is_file() { &own } else { compiled };
    let rust = fs::read_to_string(path).unwrap_or_default();
    if let Some((number, php)) = php_place(&rust, *number, file) {
        return format!("  at {file}:{number}: {php}");
    }
    let place = format!("  at {}:{number}", path.display());
    match rust.lines().nth(number.saturating_sub(1)) {
        Some(text) => format!("{place}: {}", text.trim()),
        None => place,
    }
}

// Where a build leaves this generated batch.
fn in_output(batch: &Path, output: &Path) -> PathBuf {
    output.join(batch.file_name().unwrap_or_default())
}

/// The run's log as people read it: each case by its test's name, a failure at its line of PHP.
struct Readable {
    // Per batch: the test file and the name of each case.
    names: Vec<BTreeMap<String, (String, String)>>,
    // Per batch: its folder in the output.
    folders: Vec<PathBuf>,
    root: String,
    batch: usize,
    failed: String,
}

impl Readable {
    fn new(suite: &Suite, output: &Path) -> Result<Self> {
        let names = suite.batches.iter().map(|batch| {
            let report = read_json(&batch.join("report.json"))?;
            let mut names = BTreeMap::new();
            for (file, name, rust) in cases(&report) {
                ensure!(
                    names
                        .insert(rust.into(), (file.into(), name.into()))
                        .is_none(),
                    "Duplicate case {rust} in {}",
                    batch.display()
                );
            }
            Ok(names)
        });
        Ok(Self {
            names: names.collect::<Result<_>>()?,
            folders: suite.batches.iter().map(|b| in_output(b, output)).collect(),
            root: format!("{}/", suite.root.display()),
            batch: 0,
            failed: String::new(),
        })
    }

    fn case(&self, rust: &str) -> Option<&(String, String)> {
        self.names.get(self.batch)?.get(rust)
    }

    // None: the line says nothing to people. A line it does not know stays as it is.
    fn line(&mut self, line: &str) -> Option<String> {
        let words: Vec<&str> = line.split_whitespace().collect();
        match words.as_slice() {
            // Each batch leaves one before it, in case PHP did not end its last line.
            [] => return None,
            ["BATCH", index] if index.parse::<usize>().is_ok() => {
                self.batch = index.parse().unwrap_or_default();
                return None;
            }
            [state @ ("PASS" | "SKIP" | "FAIL"), rust, seconds] => {
                self.failed = rust.to_string();
                if let (Some((file, name)), Ok(seconds)) = (self.case(rust), seconds.parse::<f64>())
                {
                    return Some(format!("{state} {seconds:7.3} s  {file}: {name}"));
                }
            }
            ["TIMEOUT", rust, seconds] => {
                if let Some((file, name)) = self.case(rust) {
                    return Some(format!("TIMEOUT after {seconds} s  {file}: {name}"));
                }
            }
            ["CRASHED", rust, signal] => {
                let when = match (*rust, self.case(rust)) {
                    (_, Some((file, name))) => format!("in  {file}: {name}"),
                    ("between", _) => "between two tests".into(),
                    ("ending", _) => "after its last test".into(),
                    _ => format!("in  {rust}"),
                };
                return Some(format!("CRASHED with {signal}: PHP stopped {when}"));
            }
            ["AT", ..] => {
                if let (Some(place), Some((file, _))) = (failed_at(line), self.case(&self.failed)) {
                    return Some(shown_place(&place, file, self.folders.get(self.batch)?));
                }
            }
            // A case that fails leaves its PHP process at half a test. Its FAIL line says why.
            ["Error:", "\"batch", "failed\""] | [_, "Incomplete", "Octane", "task"] => return None,
            _ if line.starts_with(THROWABLE) && line.contains(r#""Incomplete Octane task""#) => {
                return None;
            }
            _ => {}
        }
        if let Some(message) = line
            .strip_prefix(&self.failed)
            .and_then(|rest| rest.strip_prefix(": "))
            && !self.failed.is_empty()
        {
            return Some(format!("  {message}"));
        }
        Some(throwable(line, &self.root).unwrap_or_else(|| line.to_string()))
    }
}

// Octane writes a PHP error as one line of JSON, with the arguments of every call: whole models
// and requests. Its class, its message and where it happened are enough.
const THROWABLE: &str = r#"{"type":"throwable""#;

fn throwable(line: &str, root: &str) -> Option<String> {
    if !line.starts_with(THROWABLE) {
        return None;
    }
    let error: Value = serde_json::from_str(line).ok()?;
    let place = |at: &Value| {
        let file = at["file"].as_str()?;
        Some(format!(
            "{}:{}",
            file.strip_prefix(root).unwrap_or(file),
            at["line"]
        ))
    };
    let mut text = format!(
        "PHP: {}: {}",
        error["class"].as_str()?,
        error["message"].as_str()?
    );
    let trace = error["trace"].as_array().into_iter().flatten();
    for at in std::iter::once(&error)
        .chain(trace)
        .filter_map(place)
        .take(20)
    {
        text.push_str(&format!("\n    at {at}"));
    }
    Some(text)
}

/// The cases of a second or more are worth a look. The summary lists the longest.
const SLOW_MILLIS: u64 = 1_000;

// The slowest cases of the run, the longest first, with the milliseconds of all of them.
fn slowest(suite: &Suite, outcome: &Outcome) -> Result<(Vec<(u64, String)>, u64)> {
    let mut slow = Vec::new();
    let mut total = 0;
    for (index, times) in outcome.times.iter().chain(&outcome.failed_times) {
        let report = read_json(&suite.batches[*index].join("report.json"))?;
        for (file, name, rust) in cases(&report) {
            if let Some(&ms) = times.get(rust) {
                total += ms;
                slow.push((ms, format!("{file}: {name}")));
            }
        }
    }
    slow.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    Ok((slow, total))
}

// Each failed case, as `tests/UserTest.php: it saves a user`, and where it failed.
fn failed_tests(
    suite: &Suite,
    outcome: &Outcome,
    output: &Path,
) -> Result<Vec<(String, Option<String>)>> {
    let mut names = Vec::new();
    for key in &outcome.failed {
        let (index, case) = key;
        let report = read_json(&suite.batches[*index].join("report.json"))?;
        let found = cases(&report).find(|(_, _, rust)| rust == case);
        let (file, name) = found.map_or(("?", case.as_str()), |(file, name, _)| (file, name));
        let folder = in_output(&suite.batches[*index], output);
        let place = outcome.places.get(key);
        let place = place.map(|at| shown_place(at, file, &folder));
        names.push((format!("{file}: {name}"), place));
    }
    names.sort();
    Ok(names)
}

// The tests that the translator could not write in Rust: no run has them. PHP would not run those
// that it always skips, nor those that phpunit.xml leaves out.
fn untranslated(suite: &Suite, only: &[String]) -> Result<Vec<String>> {
    let excluded = suite.excluded()?;
    let mut found = Vec::new();
    let includes = source::selection(only);
    for (path, row) in source::read_manifest(&suite.tests)? {
        if !includes(&path) {
            continue;
        }
        let left_out = excluded.get(&path).map_or(&[][..], Vec::as_slice);
        for browser in row["browser"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            found.push(format!(
                "{path}: {browser} requires the Pest browser runner"
            ));
        }
        if row["review"].as_array().is_some_and(Vec::is_empty)
            && row["cases"].as_array().is_some_and(Vec::is_empty)
        {
            found.push(format!("{path}: no cases discovered"));
        }
        for test in row["review"].as_array().into_iter().flatten() {
            // The name has no dataset. Without a name it is not known, so it stays in the list.
            let name = test["name"].as_str();
            if test["skipped"] == true
                || name.is_some_and(|name| left_out.iter().any(|test| test == name))
            {
                continue;
            }
            // PHP runs it whole.
            let ran = |case: &Value| {
                let case_name = case[1].as_str().unwrap_or_default();
                name.map_or(case[2] == "php", |name| {
                    case_name
                        .strip_prefix(name)
                        .is_some_and(|rest| rest.is_empty() || rest.starts_with(" with data set "))
                })
            };
            if row["untranslated"] == "php"
                && row["cases"]
                    .as_array()
                    .is_some_and(|cases| cases.iter().any(ran))
            {
                continue;
            }
            let reason = test["reason"].as_str().unwrap_or("unknown reason");
            // A file that is rejected whole has no line.
            let line = test["line"].as_u64().map(|line| format!(":{line}"));
            found.push(format!("{path}{}: {reason}", line.unwrap_or_default()));
        }
    }
    Ok(found)
}

// Print each complete line of the run's log as it arrives, until the run ends.
fn follow(
    path: &Path,
    finished: &std::sync::atomic::AtomicBool,
    readable: &mut Readable,
) -> Result<()> {
    let mut log = fs::File::open(path)?;
    let mut pending = Vec::new();
    loop {
        let done = finished.load(Ordering::SeqCst);
        std::io::Read::read_to_end(&mut log, &mut pending)?;
        let complete = if done {
            pending.len()
        } else {
            pending
                .iter()
                .rposition(|&b| b == b'\n')
                .map_or(0, |i| i + 1)
        };
        if complete > 0 {
            let mut out = std::io::stdout().lock();
            let text = String::from_utf8_lossy(&pending[..complete]);
            for line in text.lines().filter_map(|line| readable.line(line)) {
                writeln!(out, "{line}")?;
            }
            out.flush()?;
            pending.drain(..complete);
        }
        if done {
            return Ok(());
        }
        // run() unparks this thread when the run ends.
        std::thread::park_timeout(std::time::Duration::from_millis(200));
    }
}

// The variables of the cases that [env] can still change: those of phpunit.xml, unless the shell sets them.
// nightwatch: its value when phpunit.xml has none, if the runner gives it one.
fn case_env(
    mut phpunit: Vec<(String, String, bool)>,
    nightwatch: Option<String>,
    shell: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> Vec<(String, std::ffi::OsString)> {
    if let Some(value) = nightwatch
        && !phpunit.iter().any(|(name, _, _)| name == NIGHTWATCH)
    {
        phpunit.push((NIGHTWATCH.into(), value, false));
    }
    phpunit
        .into_iter()
        .map(|(name, value, forced)| {
            let value = shell(&name).filter(|_| !forced).unwrap_or(value.into());
            (name, value)
        })
        .collect()
}

const NIGHTWATCH: &str = "NIGHTWATCH_ENABLED";

// Nightwatch is off, as in the phpunit.xml of a new Laravel application: it would trace each case for an
// agent that no test has. What <server> says stays, and so does the file of variables that Laravel loads in
// the cases, which a real variable would win over.
fn nightwatch(root: &Path, phpunit: &Phpunit) -> Option<String> {
    if let Some((_, value, _)) = phpunit
        .variables()
        .into_iter()
        .rev()
        .find(|(name, _, _)| name == NIGHTWATCH)
    {
        return Some(value);
    }
    let file = fs::read_to_string(root.join(".env.testing"))
        .or_else(|_| fs::read_to_string(root.join(".env")))
        .unwrap_or_default();
    let named = file.lines().any(|line| {
        let line = line.trim_start();
        let name = line
            .strip_prefix("export ")
            .unwrap_or(line)
            .split('=')
            .next();
        name.is_some_and(|name| name.trim() == NIGHTWATCH)
    });
    // Without the package, only the application's own code can read it: Pest leaves it unset.
    let installed = root.join("vendor/laravel/nightwatch").exists();
    (!named && installed).then(|| "false".into())
}

// Publish with the permissions of an ordinary file, subject to the caller's umask.
fn temporary_output(folder: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o666));
    }
    builder.tempfile_in(folder)
}

// Publish regular reports atomically. Retries keep their own counts in memory.
fn write_report(path: &Path, report: &Value) -> Result<()> {
    // Preserve links such as /dev/stdout, and write to pipes and devices in place.
    match path.symlink_metadata() {
        Ok(meta) if !meta.is_file() => {
            fs::write(path, serde_json::to_vec_pretty(report)?)?;
            return Ok(());
        }
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
        _ => {}
    }
    let file = temporary_output(path.parent().unwrap_or(Path::new(".")))?;
    serde_json::to_writer_pretty(file.as_file(), report)?;
    file.persist(path)?;
    Ok(())
}

/// How a run ended.
struct Ended {
    report: Option<Value>,
    success: bool,
    ran: Ran,
    /// The failed cases are all that went wrong.
    whole: bool,
}

// Run the failed cases again, alone, until they pass or there are no more retries. The ones that
// pass are flaky: the run succeeds, and says which they are.
fn retry(suite: &mut Suite, o: Options, output: &Path, first: Ended) -> Result<bool> {
    let report = o.report.clone();
    // A map would forget what the other cases of these files run.
    let o = Options {
        report: None,
        tia_record: false,
        ..o
    };
    let mut left = first.ran.owed.failed;
    let mut flaky = Vec::new();
    // The last run can break after its cases passed.
    let mut ended_well = false;
    let mut error = None;
    // Beside the build of the whole selection, which `suite run` can use later.
    let output = output.join("retry");
    // Another command can name this subfolder as its own --output.
    fs::create_dir_all(&output)?;
    let _lock = lock_output(&output, false)?;
    for attempt in 1..=o.retries {
        let count: usize = left.values().map(BTreeSet::len).sum();
        println!(
            "Failed cases to run again: {count} (retry {attempt} of {})",
            o.retries
        );
        let files: Vec<String> = left.keys().cloned().collect();
        // With the same numbers, a case that fails by chance would fail again.
        let o = Options {
            seed: o.seed.map(|seed| seed.wrapping_add(attempt as u64)),
            only: files.clone(),
            cases: left.clone(),
            ..o.clone()
        };
        let ended = suite
            .plan(&files, &left)
            .and_then(|()| Build::prepare(suite, &output))
            .and_then(|()| run(suite, &o, &output, true));
        let ended = match ended {
            Ok(ended) => ended,
            // What the retries before it found still counts.
            Err(found) => {
                ended_well = false;
                error = Some(found);
                break;
            }
        };
        ended_well = ended.success;
        for (file, names) in &ended.ran.passed {
            for name in names {
                // Another case of the file can have the same name.
                let has = |cases: &Cases| cases.get(file).is_some_and(|names| names.contains(name));
                if has(&ended.ran.owed.failed) || has(&ended.ran.skipped) {
                    continue;
                }
                if left.get_mut(file).is_some_and(|left| left.remove(name)) {
                    flaky.push((format!("{file}: {name}"), attempt));
                }
            }
        }
        left.retain(|_, names| !names.is_empty());
        if left.is_empty() || !ended.whole {
            break;
        }
    }
    let success = left.is_empty() && ended_well;
    if !flaky.is_empty() {
        let mut text = format!("FLAKY, failed and then passed: {}", flaky.len());
        for (name, attempt) in &flaky {
            text.push_str(&format!("\n- {name} (retry {attempt})"));
        }
        report_line(&text);
    }
    if !left.is_empty() {
        let count: usize = left.values().map(BTreeSet::len).sum();
        report_line(&format!("Cases that did not pass in any retry: {count}"));
    }
    if let Some(path) = report {
        let mut report = first.report.context("Missing the initial report")?;
        let passed = report["passed"].as_u64().unwrap_or(0) + flaky.len() as u64;
        let mut failed: Vec<String> = left
            .iter()
            .flat_map(|(file, names)| names.iter().map(move |name| format!("{file}: {name}")))
            .collect();
        failed.sort();
        report["passed"] = json!(passed);
        report["failed"] = json!(failed);
        report["success"] = json!(success);
        report["flaky"] = flaky
            .iter()
            .map(|(name, attempt)| json!({"test": name, "retry": attempt}))
            .collect();
        write_report(&path, &report)?;
    }
    error.map_or(Ok(success), Err)
}

/// One run of the compiled cases, before anything is told of it.
struct Execution {
    whole: bool,
    queue: Temporary,
    outcome: Outcome,
    success: bool,
    workers: usize,
    pools: usize,
    recording: bool,
    elapsed: f64,
    completed: usize,
    expected: usize,
    ran: Ran,
    remembered: Result<()>,
}

// `sequence`: only these cases, in their order, and nothing is printed.
fn execute(
    suite: &Suite,
    o: &Options,
    output: &Path,
    pipeline: bool,
    sequence: Option<&order::Sequence>,
    env: &[(&str, &Path)],
) -> Result<Execution> {
    let quiet = sequence.is_some();
    let config = &suite.config;
    let history = read_timings(o.timings.as_deref());
    // How many cases, and how long they take one after another.
    let (mut cases, mut millis) = (0, 0);
    for batch in &suite.batches {
        let (count, known) = case_work(&history, &read_json(&batch.join("report.json"))?);
        cases += count;
        millis += known;
    }
    // A small selection needs no more processes, each with its databases, than its cases fill.
    let workers = match o.workers {
        Some(workers) => workers.min(cases.max(1)),
        None if config.database == ":memory:" => {
            memory_processes(millis, cases, config.workers.min(workers()))
        }
        None => processes(millis, cases, config.workers),
    };
    let pools = pools_for(workers, suite.batches.len(), config.pools);
    let (mut order, mut priorities, covered) = plan(suite, &history, workers / pools)?;
    let queue = Temporary::new("suite-")?;
    let seed = o.seed.unwrap_or_else(order::new_seed);
    if !quiet {
        report_line(&format!("Durations known for {covered}/{cases} cases."));
        report_line(&order::told(o.shuffle, seed, workers));
    }
    let shuffled = match sequence {
        Some(_) => None,
        None if o.shuffle => Some(order::shuffled(suite, seed)?),
        None => None,
    };
    if let Some(sequence) = sequence.or(shuffled.as_ref()) {
        order = sequence.write(queue.path())?;
        priorities.clear();
    }
    // What the application writes to the temporary directory goes away with the run.
    let temporary = queue.path().canonicalize()?.join("t");
    fs::create_dir(&temporary)?;
    fs::write(queue.path().join("order"), serde_json::to_vec(&order)?)?;
    fs::write(
        queue.path().join("priorities"),
        serde_json::to_vec(&priorities)?,
    )?;
    let mut files = Vec::new();
    for batch in &suite.batches {
        for f in read_json(&batch.join("report.json"))?["files"]
            .as_array()
            .into_iter()
            .flatten()
        {
            let relative = f["path"].as_str().context("file path")?;
            files.push(json!(suite.root.join(relative).canonicalize()?));
        }
    }
    fs::write(queue.path().join("files"), serde_json::to_vec(&files)?)?;
    // --tia-record: each case writes the files it ran to this directory.
    let tia_dir = queue.path().join("tia");
    let mut ini_with = ini(&config.ini, millis);
    // Without the extension the run goes on and records nothing.
    let recording = o.tia_record && {
        let cache = o
            .cache
            .clone()
            .unwrap_or_else(|| suite.base.join(".laravel-test/cache"));
        match suite.tia_extension(&cache) {
            Ok(library) => {
                ini_with.insert("extension".into(), library.display().to_string());
                fs::create_dir(&tia_dir)?;
                true
            }
            Err(error) => {
                println!("::warning::TIA: not recording: {error:#}");
                false
            }
        }
    };
    let phpunit = suite.variables();
    // The environment is part of what the database is built from, but not how to reach it: a copy on
    // another server or under another name stays valid. The command below fixes the last two.
    let mut template_env: BTreeMap<String, String> = phpunit
        .iter()
        .filter(|(name, _)| {
            !matches!(
                name.as_str(),
                "DB_HOST"
                    | "DB_PORT"
                    | "DB_DATABASE"
                    | "DB_PASSWORD"
                    | "DB_SOCKET"
                    | "APP_ENV"
                    | "PULSE_ENABLED"
            )
        })
        .map(|(name, value)| (name.clone(), value.to_string_lossy().into_owned()))
        .collect();
    template_env.extend(config.env.clone());
    let settings = json!({
        "root": suite.root,
        "database": config.database,
        "databases": config.databases,
        "workers": workers,
        "pools": pools,
        "memory": config.memory,
        "ini": ini_with,
        "compiled": compiled(&config.ini, millis, &suite.base.join(".laravel-test")),
        "reuse_postgres": config.reuse_postgres,
        "parallel_prepare": config.parallel_prepare,
        "template": config.template.as_ref().map(|t| json!({"seed": t.seed, "seeder": t.seeder, "paths": t.paths, "env": template_env})),
        "unprepared": config.unprepared,
        "isolated": config.isolated,
        "cached_boot": config.cached_boot,
        "split_isolated": config.split_isolated,
        "shared": suite.shared(),
        "fresh": config.fresh,
        "limits": config.limits,
        "timeout": o.timeout.unwrap_or(config.timeout),
        "contexts": Some(suite.map()).filter(|map| map.is_file()),
        "hooks": config.hooks.as_ref().map(|p| suite.resolve(p)),
    });
    let settings_path = queue.path().join("suite.json");
    fs::write(&settings_path, serde_json::to_vec_pretty(&settings)?)?;
    let binaries: Vec<PathBuf> = suite
        .batches
        .iter()
        .map(|b| in_output(b, output).join("run"))
        .collect();
    // The pools look at this lock, which the system releases however this process ends.
    let alive_path = queue.path().join(Temporary::ALIVE);
    let mut command = Command::new("php");
    command.envs(phpunit);
    // With GSSAPI, libpq asks Kerberos for a ticket at each connection. On macOS that goes through
    // system services that a forked process cannot use, and a case can wait there forever.
    if cfg!(target_os = "macos") && std::env::var_os("PGGSSENCMODE").is_none() {
        command.env("PGGSSENCMODE", "disable");
    }
    // The allocator of macOS keeps the large blocks that a program frees, such as the pixels of an
    // image: a worker then holds gigabytes until it ends.
    if cfg!(target_os = "macos") && std::env::var_os("MallocLargeCache").is_none() {
        command.env("MallocLargeCache", "0");
    }
    command
        .envs(&config.env)
        .env("APP_ENV", "testing")
        .env("PULSE_ENABLED", "false")
        .env("UNIT_LARAVEL_ROOT", &suite.root)
        .env("UNIT_REPORT_CASES", "1")
        .env(
            "UNIT_SUITE_DETAILS",
            if o.phase == "test" { "1" } else { "0" },
        )
        .env("TMPDIR", &temporary)
        .env("UNIT_SUITE_TEMP", &temporary)
        .env("UNIT_SUITE", &settings_path)
        .env("UNIT_SUITE_ALIVE", &alive_path)
        .env("UNIT_SUITE_SEED", seed.to_string())
        .env_remove("UNIT_STATE")
        .env("DB_DATABASE", &config.database)
        .env_remove("UNIT_OCTANE_CONTEXT")
        .env_remove("UNIT_TIA_DIR")
        .current_dir(&suite.root)
        .arg("-d")
        .arg(format!("memory_limit={}", config.memory))
        .arg(suite.asset("runner/run.php"))
        .arg(queue.path())
        .args(&binaries);
    command.envs(env.iter().copied());
    let data = config
        .rust_data
        .then(|| data::Data::start(suite))
        .transpose()?;
    match &data {
        Some(data) => command.envs(data.variables()),
        None => command.env_remove("LARAVEL_TESTING_RS_DATA"),
    };
    if pipeline {
        command.env("UNIT_BUILD_QUEUE", queue.path());
    }
    if recording {
        command
            .env("UNIT_TIA_DIR", &tia_dir)
            .env("LARAVEL_TIA_ROOT", &suite.root)
            .env(
                "LARAVEL_TIA_REPOSITORY",
                tia::git::toplevel(&suite.root).unwrap_or_else(|_| suite.root.clone()),
            );
    }
    let log_path = queue.path().join("cases.log");
    // Appending: the pools write to the log at the same time.
    let log = fs::File::options()
        .create_new(true)
        .append(true)
        .open(&log_path)?;
    command.stdout(log.try_clone()?).stderr(log);
    let mut readable = Readable::new(suite, output)?;
    let started = Instant::now();
    let finished = std::sync::atomic::AtomicBool::new(false);
    let (status, followed, built) = std::thread::scope(|scope| {
        // Show the log as the batches finish, not only at the end of the run.
        let follower =
            (!quiet).then(|| scope.spawn(|| follow(&log_path, &finished, &mut readable)));
        let defer_php = cfg!(target_os = "linux")
            && pipeline
            && o.phase == "test"
            && suite.batches.len() > 1
            && config.database == ":memory:"
            && config.template.is_none()
            && config.hooks.is_none();
        let (start_php, wait_for_build) = if defer_php {
            let (start, wait) = std::sync::mpsc::channel();
            (Some(start), Some(wait))
        } else {
            (None, None)
        };
        let builder = pipeline.then(|| {
            // Leave CPU for PHP and the database while rustc runs.
            let jobs = o.jobs.unwrap_or((workers * 5 / 8).max(1));
            let order = order.clone();
            let ready = BuildQueue {
                path: queue.path().to_path_buf(),
                start_php,
            };
            scope.spawn(move || {
                build(
                    suite,
                    output,
                    jobs,
                    o.cache.clone(),
                    Some(ready),
                    Some(order),
                )
            })
        });
        let status = wait_for_build
            .is_none_or(|wait| wait.recv().is_ok())
            .then(|| command.finish().context("Cannot start php"));
        finished.store(true, Ordering::SeqCst);
        let followed = follower.map_or(Ok(()), |follower| {
            follower.thread().unpark();
            follower
                .join()
                .unwrap_or_else(|_| bail!("The log thread panicked"))
        });
        let built = builder.map_or(Ok(()), |builder| {
            builder
                .join()
                .unwrap_or_else(|_| bail!("The build thread panicked"))
                .map(drop)
        });
        (status, followed, built)
    });
    let elapsed = started.elapsed().as_secs_f64();
    if let Some(data) = data.filter(|_| !quiet) {
        println!("{}", data.report());
    }
    let outcome = read_results(queue.path(), suite.batches.len())?;
    // A bisect replay requests only part of each batch. Shuffle still owes every case.
    if let Some(sequence) = sequence {
        for (index, requested) in &sequence.0 {
            let names = &mut readable.names[*index];
            names.retain(|id, _| requested.contains(id));
            ensure!(
                names.len() == requested.len(),
                "Invalid cases in bisect replay"
            );
        }
    }
    let complete = outcome.check(readable.names)?;
    // Before anything else can end the run: the cases have already run.
    let ran = sort_cases(suite, queue.path(), &outcome)?;
    let remembered = remember(suite, o, &ran);
    let status = match status {
        Some(status) => status?,
        None => {
            built?;
            bail!("The build ended before starting PHP");
        }
    };
    followed?;
    built?;
    let completed = (0..suite.batches.len())
        .filter(|i| queue.path().join(format!("{i}.time")).is_file())
        .count();
    let expected = sequence.map_or(cases, order::Sequence::len);
    let whole = complete && completed == suite.batches.len();
    let success = status.success() && whole && outcome.failed.is_empty();
    if !quiet && let Err(error) = order::keep(suite, o, output, queue.path(), seed, &outcome) {
        println!("::warning::Cannot keep the order of this run for suite bisect: {error:#}");
    }
    Ok(Execution {
        queue,
        outcome,
        success,
        whole,
        workers,
        pools,
        recording,
        elapsed,
        completed,
        expected,
        ran,
        remembered,
    })
}

fn run(suite: &Suite, o: &Options, output: &Path, pipeline: bool) -> Result<Ended> {
    let config = &suite.config;
    let Execution {
        queue,
        outcome,
        success,
        whole,
        workers,
        pools,
        recording,
        elapsed,
        completed,
        expected,
        ran,
        remembered,
    } = execute(suite, o, output, pipeline, None, &[])?;
    let tia_dir = queue.path().join("tia");
    report_line(&format!(
        "**Rust suite** {} passed, {} skipped, {} failed of {expected} cases in {:.1} s ({} workers, {} pools, laravel-testing-rs {}).",
        outcome.passed,
        outcome.skipped,
        outcome.failed.len(),
        elapsed,
        workers,
        pools,
        env!("CARGO_PKG_VERSION")
    ));
    let whole_count = suite
        .batches
        .iter()
        .map(|b| {
            read_json(&b.join("report.json")).map(|m| m["whole"].as_array().map_or(0, Vec::len))
        })
        .sum::<Result<usize>>()?;
    if whole_count > 0 {
        report_line(&format!(
            "{whole_count} cases were scheduled to run whole in PHP."
        ));
    }
    let broken = broken_batches(&suite.batches, queue.path(), &outcome);
    if !broken.is_empty() {
        report_line(&format!(
            "The run failed because PHP ended with an error in batches where no case failed: {}",
            broken.join(", ")
        ));
    }
    if recording && let Some(path) = &o.tia_map {
        // A map of another kind or version is started over.
        let mut map = recorded_map(path).unwrap_or_default();
        let commit = Command::new("git")
            .current_dir(&suite.root)
            .args(["rev-parse", "HEAD"])
            .answer()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_string())
            .unwrap_or_default();
        if map.commit != commit && !map.tests.is_empty() {
            match suite.changes_since(&map.commit) {
                Ok(changes) => impact::forget(&mut map, &changes),
                Err(_) => map.tests.clear(),
            }
        }
        // The test files with a case that failed or did not run.
        let owed = ran.owed.failed.keys().chain(ran.owed.not_run.keys());
        let unfinished = owed.cloned().collect();
        let recorded = impact::record(&mut map, &tia_dir, &suite.root, &commit, &unfinished);
        if recorded == 0 {
            // Saved, it would claim this commit with what the tests ran on an earlier one.
            println!("::warning::TIA: no case reported its functions, so the map stays as it was");
        } else {
            // Another run may be reading the map: Map::save replaces it whole.
            map.save(path)?;
        }
        let (processes, bytes) = fs::read_dir(&tia_dir).into_iter().flatten().flatten().fold(
            (0, 0),
            |(count, bytes), entry| {
                (
                    count + 1,
                    bytes + entry.metadata().map(|m| m.len()).unwrap_or(0),
                )
            },
        );
        report_line(&format!(
            "TIA: recorded the functions of {recorded} test files ({} known, {} functions in {} application files) in {}; {processes} processes reported {} MB",
            map.tests.len(),
            map.functions.len(),
            map.files.len(),
            path.display(),
            bytes / 1_000_000
        ));
    } else if o.tia_record {
        report_line("TIA: nothing recorded (see the warning above); the map stays as it was");
    }
    let (slow, millis) = slowest(suite, &outcome)?;
    let long = slow.iter().filter(|(ms, _)| *ms >= SLOW_MILLIS);
    let (count, taken) = long.fold((0, 0), |(count, sum), (ms, _)| (count + 1, sum + ms));
    if count > 0 {
        let mut text = format!(
            "Tests of 1 s or more: {count}, {} % of the time of all. The slowest:",
            taken * 100 / millis.max(1)
        );
        for (ms, name) in slow.iter().take(count.min(10)) {
            text.push_str(&format!("\n- {:.1} s  {name}", *ms as f64 / 1000.0));
        }
        report_line(&text);
    }
    let untranslated = untranslated(suite, &o.only)?;
    if !untranslated.is_empty() {
        report_line(&format!(
            "Tests that did not run, as they could not be translated: {}\n- {}",
            untranslated.len(),
            untranslated[..untranslated.len().min(20)].join("\n- ")
        ));
    }
    let failed = failed_tests(suite, &outcome, output)?;
    for (name, place) in failed.iter().take(200) {
        println!("Failed: {name}");
        if let Some(place) = place {
            println!("{place}");
        }
    }
    let failed: Vec<&String> = failed.iter().map(|(name, _)| name).collect();
    let report = if let Some(path) = &o.report {
        let report = json!({
            "runner": {"name": "laravel-testing-rs", "version": env!("CARGO_PKG_VERSION"), "engine": "octane-fork-pool",
                "octane": true, "workers": workers, "pools": pools, "pipeline": pipeline,
                "cached_boot": config.cached_boot, "reuse_postgres": config.reuse_postgres,
                "unprepared": config.unprepared, "isolated": config.isolated, "shared": suite.shared(),
                "fresh": config.fresh.len()},
            "seconds": elapsed,
            "expected": expected,
            "passed": outcome.passed,
            "skipped": outcome.skipped,
            "whole_in_php": whole_count,
            "failed": failed,
            "slowest": slow.iter().take(50).map(|(ms, name)| json!({"test": name, "seconds": *ms as f64 / 1000.0})).collect::<Vec<_>>(),
            "untranslated": untranslated,
            "completed_batches": completed,
            "batches": suite.batches.len(),
            "success": success,
            "shard": o.shard.map(|(part, of)| json!({"part": part, "of": of, "split": o.split})),
        });
        write_report(path, &report)?;
        Some(report)
    } else {
        None
    };
    // After the results: the next run needs those files, this one does not.
    remembered?;
    let whole = whole && broken.is_empty();
    Ok(Ended {
        report,
        success,
        ran,
        whole,
    })
}

// Compare with this path's ancestors only: two aliases can both be selected.
fn follows_directory(path: &Path) -> bool {
    let Ok(target) = path.canonicalize() else {
        return false;
    };
    !path
        .ancestors()
        .skip(1)
        .any(|parent| parent.canonicalize().is_ok_and(|p| p == target))
}

fn is_test(path: &str) -> bool {
    path.starts_with("tests/") && path.ends_with("Test.php") && !path.starts_with("tests/Browser/")
}

// Beside the contexts map: the tests of the groups that phpunit.xml leaves out.
const EXCLUDED: &str = "feature-excluded.json";

/// What Pest says of every test file, translated or not, and all that the contexts map is made of.
/// It is beside the map, with its name and .answers.json.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
struct Answers {
    files: BTreeMap<String, Answer>,
    /// The test files that declare a trait of some test. Nothing else loads it, so the map has a copy.
    #[serde(default)]
    sources: BTreeMap<String, Source>,
    /// The other files of the project that PHP read to answer, with their sha256: one can change any answer.
    #[serde(default)]
    read: BTreeMap<String, String>,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Answer {
    /// The test file it is for.
    sha256: String,
    /// The one that asked: see `Suite::asker`.
    #[serde(default)]
    by: String,
    /// The test case. None: the file runs without Laravel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    base: Option<String>,
    /// The protected properties of the test case that Rust reads, such as `?\\App\\User $user`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    properties: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    traits: Vec<String>,
    /// Its traits with a createApplication() of their own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    first: Vec<String>,
    /// Those of its traits that a test file declares, with that file.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    local: BTreeMap<String, String>,
    /// Its tests in the groups that phpunit.xml leaves out.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    excluded: Vec<String>,
    /// The file gives uses() to other files too.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    elsewhere: bool,
    /// The base is the PHPUnit class of the file itself.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    class: bool,
    /// It has no tests, so it is not in the map.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    phpunit: bool,
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
struct Source {
    sha256: String,
    /// The traits that `text` declares.
    traits: Vec<String>,
    text: String,
}

impl Answers {
    fn path(map: &Path) -> PathBuf {
        map.with_extension("answers.json")
    }

    // Those beside the map. None if the file does not parse, such as in the middle of a merge.
    fn read(map: &Path) -> Self {
        fs::read(Self::path(map))
            .ok()
            .and_then(|text| serde_json::from_slice(&text).ok())
            .unwrap_or_default()
    }

    // Whether they can take the ones of a few files: Pest answered this contexts.php for all.
    fn are_whole(&self, asker: &str) -> bool {
        !self.files.is_empty() && self.files.values().all(|answer| answer.by == asker)
    }

    // Whether Pest answered for the test file as it is, and the copies of its traits are here.
    fn is_current(&self, root: &Path, path: &str) -> bool {
        self.files.get(path).is_some_and(|answer| {
            same(root, path, &answer.sha256)
                && answer.local.iter().all(|(name, file)| {
                    let source = self.sources.get(file);
                    source.is_some_and(|source| source.traits.contains(name))
                })
        })
    }

    // Take these, and forget the tests that no longer exist.
    fn add(&mut self, new: Answers, root: &Path) {
        self.files.extend(new.files);
        self.sources.extend(new.sources);
        // The other answers are still of the file as it was for them.
        for (file, sha256) in new.read {
            self.read.entry(file).or_insert(sha256);
        }
        self.files.retain(|path, _| root.join(path).is_file());
        let files = &self.files;
        self.sources
            .retain(|file, _| files.values().any(|a| a.local.values().any(|f| f == file)));
    }

    // One line per file, so that two branches change different ones.
    fn text(&self) -> Result<String> {
        fn lines<T: Serialize>(rows: &BTreeMap<String, T>) -> Result<String> {
            let rows = rows
                .iter()
                .map(|(path, row)| {
                    Ok(format!(
                        "\n{}: {}",
                        json!(path),
                        serde_json::to_string(row)?
                    ))
                })
                .collect::<Result<Vec<_>>>()?;
            Ok(rows.join(","))
        }
        Ok(format!(
            "{{\"files\": {{{}\n}},\n\"sources\": {{{}\n}},\n\"read\": {{{}\n}}}}\n",
            lines(&self.files)?,
            lines(&self.sources)?,
            lines(&self.read)?
        ))
    }

    // The contexts map. PHP declares a class when a test needs it: one whose test case or trait is
    // gone, an error that PHP 8.4 cannot catch, does not stop the tests that do not use it.
    fn map(&self, prefix: &str, project_trait: Option<&str>) -> String {
        let mut cases = String::new();
        for (file, source) in &self.sources {
            for name in &source.traits {
                cases += &format!("        case {}:\n", quoted(name));
            }
            // A namespace cannot be inside a function. The text declares all its traits.
            cases += &format!(
                "            // From {file}\n            if (!isset($copied[{0}])) {{\n                $copied[{0}] = true;\n                eval({1});\n            }}\n            return;\n",
                quoted(file),
                quoted(&source.text)
            );
        }
        let mut classes = BTreeMap::new();
        let mut entries = String::new();
        for (path, answer) in self.files.iter().filter(|(_, answer)| !answer.phpunit) {
            // A PHPUnit class is its own context, once it has the runner's trait.
            if answer.class
                && let Some(class) = &answer.base
            {
                let (file, class) = (quoted(path), quoted(class));
                cases += &format!(
                    "        case {class}:\n            \\PestRustUnit\\TestClass::load({file},{class});\n            return;\n"
                );
                entries += &format!("    {file} => {class},\n");
                continue;
            }
            let class = answer.base.as_ref().map(|base| {
                let traits = ["PestRustUnit\\FeatureLifecycle"]
                    .into_iter()
                    // The project's own trait, declared in its hook file, joins every context class.
                    .chain(project_trait)
                    .chain(answer.traits.iter().map(String::as_str))
                    .map(|name| format!("                use \\{name};\n"));
                // Rust reads test properties from outside the class, such as Laravel's $app.
                let properties = ["$app"]
                    .into_iter()
                    .chain(answer.properties.iter().map(String::as_str))
                    .map(|property| format!("                public {property};\n"));
                // PHPUnit orders the hooks by the class that declares each one. Before PHP 8.5 the methods of a parent
                // come before those of the traits, and Pest's class always has one of its own first: its test.
                let own =
                    "                public function laravelTestingRsTest(): void {}\n".to_owned();
                let body: String = traits.chain(properties).chain([own]).collect();
                let mut parent = format!("\\{base}");
                if !answer.first.is_empty() {
                    let uses: String = answer
                        .first
                        .iter()
                        .map(|name| format!(" use \\{name};"))
                        .collect();
                    let between = format!("extends {parent} {{{uses} }}");
                    parent = format!("{prefix}_{}", hex(&Sha256::digest(&between)));
                    classes.insert(parent.clone(), between);
                }
                let body = format!("extends {parent} {{\n{body}            }}");
                let name = format!("{prefix}_{}", hex(&Sha256::digest(&body)));
                classes.insert(name.clone(), body);
                name
            });
            let class = class.map_or("null".into(), |name| quoted(&name));
            entries += &format!("    {} => {class},\n", quoted(path));
        }
        for (name, body) in classes {
            cases += &format!(
                "        case {}:\n            class {name} {body}\n            return;\n",
                quoted(&name)
            );
        }
        format!(
            "<?php\n// Written by `cargo laravel-test suite`, from the .answers.json file beside it.\nspl_autoload_register(static function (string $class): void {{\n    static $copied = [];\n    switch ($class) {{\n{cases}    }}\n}}, prepend: true);\nreturn [\n{entries}];\n"
        )
    }
}

fn same(root: &Path, file: &str, sha256: &str) -> bool {
    digest(&root.join(file)).is_ok_and(|now| now == sha256)
}

// A string of PHP.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

// Pest's answers for these test files, or for all of them if there is none, and whether they are
// for all. It can answer for more files.
fn ask(suite: &Suite, files: &[String]) -> Result<(Answers, bool)> {
    let asker = suite.asker()?;
    let list = suite.generated.join("contexts-files.json");
    let output = suite.generated.join("contexts-answers.json");
    let all = suite.generated.join("contexts-all.json");
    fs::write(&list, serde_json::to_vec(files)?)?;
    fs::write(&all, serde_json::to_vec(&suite.test_files(&[])?)?)?;
    let status = Command::new("php")
        .current_dir(&suite.root)
        .env("APP_ENV", "testing")
        .env("PULSE_ENABLED", "false")
        .arg("-d")
        .arg("memory_limit=4G")
        .arg(suite.asset("runner/contexts.php"))
        .args([&output, &all, &list])
        .stdin(Stdio::null())
        .finish()?;
    if !status.success() {
        ensure!(!files.is_empty(), "Pest cannot load the test files");
        // Such as one that uses a trait of another test file, which only loading that one declares.
        println!(
            "Asking Pest for all the test files, as these cannot be loaded without the others"
        );
        return ask(suite, &[]);
    }
    let mut answers: Answers =
        serde_json::from_slice(&fs::read(&output)?).context("Invalid answers of contexts.php")?;
    ensure!(
        asker == suite.asker()?,
        "Shared test inputs changed while Pest loaded the tests"
    );
    for answer in answers.files.values_mut() {
        answer.by.clone_from(&asker);
    }
    Ok((answers, files.is_empty()))
}

// Keep the new answers beside the map, and write the map and the list of excluded tests that come
// from all of them. `whole`: the new ones are for all the test files.
fn store_contexts(suite: &Suite, (new, whole): (Answers, bool)) -> Result<()> {
    let map = suite.map();
    let locked = lock(&suite.tests)?;
    if map.exists() && !map.is_file() {
        bail!("Cannot write {}", map.display());
    }
    if map.is_symlink()
        || (map.try_exists()?
            && !fs::read(&map)
                .with_context(|| format!("Cannot write {}", map.display()))?
                .starts_with(b"<?php\n// Written by \x60cargo laravel-test suite\x60,"))
    {
        bail!("Refusing to replace user contexts file {}", map.display());
    }
    let mut answers = Answers::default();
    if !whole {
        // Another run, or a checkout, can have changed them while Pest worked.
        answers = Answers::read(&map);
        if !answers.are_whole(&suite.asker()?) {
            drop(locked);
            return store_contexts(suite, ask(suite, &[])?);
        }
    }
    answers.add(new, &suite.root);
    let mut excluded = Vec::new();
    answers
        .files
        .iter()
        .filter(|(_, answer)| !answer.excluded.is_empty())
        .map(|(path, answer)| (path, &answer.excluded))
        .collect::<BTreeMap<_, _>>()
        .serialize(&mut serde_json::Serializer::with_formatter(
            &mut excluded,
            serde_json::ser::PrettyFormatter::with_indent(b"    "),
        ))?;
    excluded.push(b'\n');
    let project_trait = suite.config.project_trait.as_deref();
    let text = answers.map(&suite.config.prefix, project_trait);
    // The answers last, so that an error before them leaves the old ones.
    let written = write_changed(&[
        (map.with_file_name(EXCLUDED), excluded),
        (map.clone(), text.into_bytes()),
        (Answers::path(&map), answers.text()?.into_bytes()),
    ])?;
    for path in written.iter().filter(|path| **path != Answers::path(&map)) {
        println!("Wrote {}", path.display());
    }
    Ok(())
}

// Write the files that do not have this content, in order, and give their paths. None is replaced
// until all are written, so a full disk leaves the old ones. Another run can read them meanwhile.
fn write_changed(files: &[(PathBuf, Vec<u8>)]) -> Result<Vec<PathBuf>> {
    let stage = |path: &Path| beside(path, ".tmp");
    let changed: Vec<_> = files
        .iter()
        .filter(|(path, text)| !fs::read(path).is_ok_and(|now| now == *text))
        .collect();
    let write = || -> Result<()> {
        let failed = |path: &Path| format!("Cannot write {}", path.display());
        for (path, text) in &changed {
            fs::write(stage(path), text).with_context(|| failed(path))?;
        }
        for (path, _) in &changed {
            fs::rename(stage(path), path).with_context(|| failed(path))?;
        }
        Ok(())
    };
    let written = write();
    if written.is_err() {
        for (path, _) in &changed {
            let _ = fs::remove_file(stage(path));
        }
    }
    written?;
    Ok(changed.iter().map(|(path, _)| path.clone()).collect())
}

// The answers for a run of these test files. When only a file that the tests read asks for all of them, a test that
// cannot be loaded does not stop the others: the run has the answers of before, and the next one asks again.
fn ask_before(suite: &Suite, files: &[String], asked: &[String]) -> Result<(Answers, bool)> {
    ask(suite, asked).or_else(|error| {
        let rest = suite.to_ask(files, false)?;
        if !asked.is_empty() || rest.as_ref().is_some_and(Vec::is_empty) {
            return Err(error);
        }
        println!("Keeping the earlier answers of Pest: {error:#}");
        rest.map_or(Ok((Answers::default(), false)), |rest| ask(suite, &rest))
    })
}

// Before a run of these test files: translate the ones that changed and ask Pest for the class of
// each one meanwhile, which takes less time.
fn prepare(suite: &Suite, jobs: usize, files: &[String]) -> Result<()> {
    let stale = suite.stale(files)?;
    let to_ask = suite.to_ask(files, true)?;
    std::thread::scope(|scope| -> Result<()> {
        let answers = to_ask.map(|asked| scope.spawn(move || ask_before(suite, files, &asked)));
        if !stale.is_empty() {
            translate(suite, jobs, &stale)?;
        }
        let answers = answers.map_or(Ok((Answers::default(), false)), |answers| {
            answers
                .join()
                .unwrap_or_else(|_| bail!("The contexts thread panicked"))
        })?;
        if files.is_empty() {
            return Ok(());
        }
        store_contexts(suite, answers)
    })
}

// A partial translation rewrites the manifest without reordering the other rows.
fn manifest_row(text: &mut Vec<u8>, row: &Value) -> Result<()> {
    use serde::ser::SerializeMap;
    let row = row.as_object().context("manifest row")?;
    let mut serializer = serde_json::Serializer::new(text);
    let mut map = serde::Serializer::serialize_map(&mut serializer, Some(row.len()))?;
    let first = ["sha256", "cases", "inactive"];
    for key in first {
        if let Some(value) = row.get(key) {
            map.serialize_entry(key, value)?;
        }
    }
    for (key, value) in row {
        if !first.contains(&key.as_str()) {
            map.serialize_entry(key, value)?;
        }
    }
    map.end()?;
    Ok(())
}

// One line per test file, as source.php writes them. Write into the final buffer
// so large manifests need no second copy for the rows or their fields.
fn write_manifest(tests: &Path, manifest: &BTreeMap<String, Value>) -> Result<()> {
    let mut text = b"{\n".to_vec();
    for (path, row) in manifest {
        if text.len() > 2 {
            text.extend_from_slice(b",\n");
        }
        serde_json::to_writer(&mut text, path)?;
        text.extend_from_slice(b": ");
        manifest_row(&mut text, row)?;
    }
    text.extend_from_slice(b"\n}\n");
    write_changed(&[(tests.join("manifest.json"), text)])?;
    Ok(())
}

// The rows of the manifest; none before the first translation.
fn manifest(tests: &Path) -> Result<BTreeMap<String, Value>> {
    if tests.join("manifest.json").is_file() {
        source::read_manifest(tests)
    } else {
        Ok(BTreeMap::new())
    }
}

// One run at a time changes the translation and the contexts map, from reading the manifest to
// writing it. Do not hold it while Pest or the translator work, nor take it twice.
fn lock(tests: &Path) -> Result<fs::File> {
    let lock = fs::File::open(tests)?;
    lock.lock()
        .with_context(|| format!("Cannot lock {}", tests.display()))?;
    Ok(lock)
}

// Remove the translation of the selected tests whose PHP file no longer exists.
fn forget_deleted(root: &Path, tests: &Path, only: &[String]) -> Result<()> {
    let _lock = lock(tests)?;
    let mut manifest = manifest(tests)?;
    let includes = source::selection(only);
    let deleted: Vec<String> = manifest
        .keys()
        .filter(|path| includes(path) && !root.join(path).is_file())
        .cloned()
        .collect();
    if deleted.is_empty() {
        return Ok(());
    }
    for path in &deleted {
        let _ = fs::remove_file(source::rust_path(tests, path)?);
        manifest.remove(path);
        println!("Removed the translation of {path}, which no longer exists");
    }
    write_manifest(tests, &manifest)
}

// Translate the Pest files into a new directory, format it, and only then replace the old one.
fn translate(suite: &Suite, jobs: usize, only: &[String]) -> Result<()> {
    let started = Instant::now();
    let stage = tempfile::tempdir_in(&suite.tests)?;
    let options = suite.generated.join("translate.json");
    let settings = &suite.config.translate;
    // Beside what `suite test` keeps, once it has run.
    let home = suite.base.join(".laravel-test");
    let index = home.is_dir().then(|| home.join("translator.index"));
    let left_out = suite.left_out()?;
    fs::write(
        &options,
        serde_json::to_vec(
            &json!({"target": stage.path(), "helpers": settings.helpers, "sources": settings.sources,
            "preserve_inactive": settings.preserve_inactive, "jobs": jobs, "only": only,
            "whole": settings.untranslated == Untranslated::Php, "skip": left_out,
            "files": suite.test_files(only)?, "datasets": suite.asset("runner/datasets.php"), "index": index}),
        )?,
    )?;
    // Reading the translator and the parser takes PHP longer than one test does, so it keeps them
    // compiled. This only saves time: without the folder, it reads them.
    let vendor = fs::read(suite.root.join("vendor/composer/installed.json")).unwrap_or_default();
    let kept = home
        .is_dir()
        .then(|| crate::migration::keep(&home.join("translator"), &vendor).ok())
        .flatten();
    let mut command = Command::new("php");
    if let Some(kept) = &kept {
        let cache = format!("opcache.file_cache={}", kept.join("opcache").display());
        for setting in [
            "opcache.enable=1",
            "opcache.enable_cli=1",
            "opcache.file_cache_only=1",
            "opcache.validate_timestamps=1",
            "opcache.jit=disable",
            &cache,
        ] {
            command.args(["-d", setting]);
        }
    }
    let script = kept.map_or_else(|| suite.asset("source.php"), |kept| kept.join("source.php"));
    let status = command
        .current_dir(&suite.root)
        .env(
            "LARAVEL_TEST_PARSER_AUTOLOAD",
            suite.root.join("vendor/autoload.php"),
        )
        .arg("-d")
        .arg("memory_limit=4G")
        .arg(script)
        .arg(&options)
        .finish()?;
    ensure!(
        status.success(),
        "The translation failed; the previous files are unchanged"
    );
    let mut manifest = source::read_manifest(stage.path())?;
    let translator = crate::migration::translator();
    for row in manifest.values_mut() {
        row.as_object_mut()
            .context("manifest row")?
            .insert("translator".into(), json!(translator));
    }
    let mut files = Vec::new();
    for path in manifest.keys() {
        let file = source::rust_path(stage.path(), path)?;
        if file.is_file() {
            files.push((file, source::rust_path(&suite.tests, path)?));
        }
    }
    let translated: Vec<PathBuf> = files.iter().map(|(file, _)| file.clone()).collect();
    source::share(stage.path(), &translated)?;
    // All at the same time, each with a share of the files. A command line has a limit.
    let mut formats = Vec::new();
    let mut started_all = Ok(());
    for chunk in files.chunks(files.len().div_ceil(jobs.max(1)).clamp(1, 1000)) {
        let child = Command::new("rustfmt")
            .args([
                "--edition",
                "2021",
                "--config",
                "max_width=120,use_small_heuristics=Max",
            ])
            .args(chunk.iter().map(|(file, _)| file))
            .launch();
        match child {
            Ok(child) => formats.push(child),
            Err(error) => {
                started_all = Err(error).context("Cannot start rustfmt");
                break;
            }
        }
    }
    // Wait for all before any error: they write in the folder that goes away.
    let formatted: Vec<_> = formats.iter_mut().map(|child| child.wait()).collect();
    started_all?;
    for status in formatted {
        ensure!(
            status?.success(),
            "rustfmt rejected the translation; the previous files are unchanged"
        );
    }
    for (file, _) in &files {
        let code = fs::read_to_string(file)?;
        if let Some(code) = source::indented(&code) {
            fs::write(file, code)?;
        }
    }
    let _lock = lock(&suite.tests)?;
    let mut kept = self::manifest(&suite.tests)?;
    if !only.is_empty() {
        source::merge(&suite.tests, stage.path())?;
    }
    let includes = source::selection(only);
    for path in kept.keys().filter(|path| includes(path)) {
        let _ = fs::remove_file(source::rust_path(&suite.tests, path)?);
    }
    kept.retain(|path, _| !includes(path));
    for path in source::shared_files(&suite.tests)
        .into_iter()
        .chain([suite.tests.join(source::ENUMS)])
    {
        let _ = fs::remove_file(&path);
        let new = stage.path().join(path.file_name().context("file name")?);
        if new.is_file() {
            fs::rename(new, path)?;
        }
    }
    for (from, to) in &files {
        fs::create_dir_all(to.parent().context("test directory")?)?;
        fs::rename(from, to)?;
    }
    kept.extend(manifest);
    write_manifest(&suite.tests, &kept)?;
    println!(
        "Translated {} files in {:.1} s",
        files.len(),
        started.elapsed().as_secs_f64()
    );
    Ok(())
}

// Leaves out the files without active cases, now that all are translated. False when none is left.
fn drop_idle(suite: &Suite, only: &mut Vec<String>) -> Result<bool> {
    let idle = suite.idle()?;
    only.retain(|file| !idle.contains(file));
    if only.is_empty() {
        println!("{NOTHING_AFFECTED}");
    }
    Ok(!only.is_empty())
}

// Other tests can have batches and cases of the same names: `run` needs those that it plans.
fn check_built(suite: &Suite, output: &Path) -> Result<()> {
    for batch in &suite.batches {
        let folder = in_output(batch, output);
        let planned = read_json(&batch.join("report.json"))?;
        let built = read_json(&folder.join("report.json"))
            .with_context(|| format!("{} has no build of these tests", output.display()))?;
        let files = |report: &Value| -> Vec<(PathBuf, Value)> {
            let files = report["files"].as_array().into_iter().flatten();
            files
                .map(|file| {
                    // The build has the whole path.
                    let path = suite.root.join(file["path"].as_str().unwrap_or_default());
                    (path.canonicalize().unwrap_or(path), file["sha256"].clone())
                })
                .collect()
        };
        ensure!(
            files(&planned) == files(&built)
                && planned["cases"] == built["cases"]
                && digest(&batch.join("tests.rs"))? == digest(&folder.join("tests.rs"))?,
            "{} was built from other tests, or for another folder of the application: build again, with the same tests, --shard and --timings",
            folder.display()
        );
    }
    Ok(())
}

// The checks of a build, for all that --shard splits: a part without tests builds nothing.
fn check_translated(suite: &Suite, only: &[String]) -> Result<()> {
    let mut manifest = source::read_manifest(&suite.tests)?;
    let excluded = suite.excluded()?;
    let mut files: BTreeSet<String> = suite.test_files(only)?.into_iter().collect();
    let known = manifest.keys();
    files.extend(known.filter(|p| source::selected(only, p)).cloned());
    for path in files {
        let row = manifest
            .get_mut(&path)
            .with_context(|| format!("Not translated: {path}. Run suite translate"))?;
        // phpunit.xml leaves all its tests out, so no build has it.
        if let Some(left_out) = excluded.get(&path)
            && !source::leave_out(row, left_out)
        {
            continue;
        }
        ensure!(
            Some(digest(&suite.root.join(&path))?.as_str()) == row["sha256"].as_str(),
            "Stale translation of {path}: translate the suite again"
        );
    }
    Ok(())
}

// Leave the files of --shard. False without any.
fn take_part(suite: &Suite, o: &mut Options) -> Result<bool> {
    let Some((part, of)) = o.shard else {
        return Ok(true);
    };
    check_translated(suite, &o.only)?;
    // Only a profile that the command names: the one of each machine would make other parts.
    let history = read_timings(o.timings.as_deref());
    let (files, split) = shard::files(suite, &o.only, (part, of), &history)?;
    report_line(&format!(
        "Part {part} of {of}: {} test files. Every part must be of this split: {split}",
        files.len()
    ));
    // CI can read the report of every part.
    let nothing = |untranslated: &[String]| -> Result<bool> {
        if let Some(path) = &o.report {
            let report = json!({
                "runner": {"name": "laravel-testing-rs", "version": env!("CARGO_PKG_VERSION")},
                "seconds": 0.0, "expected": 0, "passed": 0, "skipped": 0, "failed": [], "slowest": [],
                "untranslated": untranslated, "completed_batches": 0, "batches": 0, "success": true,
                "shard": {"part": part, "of": of, "split": split},
            });
            write_report(path, &report)?;
        }
        Ok(false)
    };
    let any = suite.test_files(&o.only)?.len()
        + source::read_manifest(&suite.tests)?
            .keys()
            .filter(|p| source::selected(&o.only, p))
            .count();
    if any == 0 {
        // The whole selection has no test file: the plan says so.
        return Ok(true);
    }
    if files.is_empty() {
        println!("Nothing to run: there are more parts than test files");
        return nothing(&[]);
    }
    // Without a test in any part, the selection fails as it does whole.
    if suite.has_tests(&o.only)? && !suite.has_tests(&files)? {
        println!("Nothing to run: no test file of this part has a test that runs in Rust");
        let missing = untranslated(suite, &files)?;
        if !missing.is_empty() {
            report_line(&format!(
                "Tests that did not run, as they could not be translated: {}\n- {}",
                missing.len(),
                missing.join("\n- ")
            ));
        }
        return nothing(&missing);
    }
    o.only = files;
    o.split = Some(split);
    Ok(true)
}

// A build replaces the binaries and the PHP of the output folder, that another run can be using. Runs
// of what `build` left there only read it.
fn lock_output(output: &Path, reads: bool) -> Result<fs::File> {
    use std::fs::TryLockError;
    let path = output.join("run.lock");
    let file =
        fs::File::create(&path).with_context(|| format!("Cannot write {}", path.display()))?;
    let tried = if reads {
        file.try_lock_shared()
    } else {
        file.try_lock()
    };
    match tried {
        Ok(()) => {}
        Err(TryLockError::WouldBlock) => {
            println!(
                "Waiting for another run that uses {} to finish.",
                output.display()
            );
            if reads {
                file.lock_shared()
            } else {
                file.lock()
            }
            .with_context(|| format!("Cannot lock {}", path.display()))?;
        }
        Err(TryLockError::Error(error)) => {
            return Err(error).with_context(|| format!("Cannot lock {}", path.display()));
        }
    }
    Ok(file)
}

const NOTHING_AFFECTED: &str = "TIA: the change affects no test; nothing to run";

pub fn main(args: &[String]) -> Result<()> {
    if let [phase, path] = args
        && phase == "__data-sqlite"
    {
        return data::sqlite(path);
    }
    if args.first().is_some_and(|phase| phase == "data") {
        return data::wrap(&args[1..]);
    }
    let mut o = options(args)?;
    if o.phase == "init" {
        doctor::init(&o.config_path)?;
    }
    let mut suite = Suite::load(&o.config_path)?;
    if ["init", "doctor"].contains(&o.phase.as_str()) {
        if !doctor::doctor(&suite)? {
            std::process::exit(1);
        }
        return Ok(());
    }
    // The first word of `suite browser` says against which application.
    if o.phase != "browser" {
        o.only = suite.select(&o.only)?;
    }
    ensure!(
        !o.tia_record || o.tia_map.is_some(),
        "--tia-record needs --tia-map FILE"
    );
    // The map has the tests of `suite test`, and the code in PHP that they ran.
    ensure!(
        o.phase != "browser" || !o.tia && !o.tia_record,
        "suite browser has no --tia: give the test files or folders to run"
    );
    // Whether --tia chose the files of o.only.
    let mut chosen = false;
    if (o.tia || o.phase == "impact") && o.phase != "contexts" {
        let changed = match &o.changed {
            Some(list) => {
                let text = fs::read_to_string(list)
                    .with_context(|| format!("Cannot read {}", list.display()))?;
                // A unified diff (git diff -U0) gives the changed lines; a list of paths, whole files.
                Some(if text.starts_with("diff --git ") {
                    tia::git::parse_diff(&text)
                } else {
                    text.lines()
                        .filter(|line| !line.is_empty())
                        .map(|path| tia::FileChange {
                            path: path.to_string(),
                            kind: tia::ChangeKind::Modified,
                            hunks: Vec::new(),
                        })
                        .collect()
                })
            }
            None => None,
        };
        let granularity = match o
            .tia_granularity
            .as_deref()
            .unwrap_or(&suite.config.tia_granularity)
        {
            "function" => tia::select::Granularity::Function,
            "file" => tia::select::Granularity::File,
            other => bail!("tia granularity {other:?}: expected \"function\" or \"file\""),
        };
        // `suite rust` also runs the application in Rust, its helpers, its schema and this
        // configuration.
        let outside: Vec<PathBuf> = if o.phase == "rust" {
            // Out of the test files a change reaches, only those of [rust] tests run here.
            if o.only.is_empty() {
                o.only = suite.select(&suite.backend()?.tests)?;
            }
            let mut paths = rust::inputs(&suite);
            paths.push(o.config_path.clone());
            paths
                .into_iter()
                .map(|path| {
                    path.canonicalize().unwrap_or_else(|_| {
                        lexical(&std::env::current_dir().unwrap_or_default().join(&path))
                    })
                })
                .collect()
        } else {
            // What this runner reads for every test, unlike the map of contexts, that grows with them.
            let repository = tia::git::toplevel(&suite.root).ok();
            let hooks = suite.config.hooks.as_ref().map(|path| suite.resolve(path));
            hooks
                .into_iter()
                .chain([o.config_path.clone()])
                .filter_map(|path| path.canonicalize().ok())
                .filter(|path| repository.as_ref().is_some_and(|top| path.starts_with(top)))
                .collect()
        };
        let selected = suite.impact(
            &o.only,
            changed,
            o.tia_map.as_deref(),
            granularity,
            &outside,
        )?;
        if o.phase == "impact" {
            return Ok(());
        }
        if let Some(files) = selected {
            if files.is_empty() {
                println!("{NOTHING_AFFECTED}");
                return Ok(());
            }
            o.only = files;
            chosen = true;
        }
    }
    match o.phase.as_str() {
        "contexts" => return store_contexts(&suite, ask(&suite, &[])?),
        "translate" => {
            return translate(&suite, o.jobs.unwrap_or_else(workers), &o.only);
        }
        "rust" => {
            if o.check {
                return rust::check(
                    &suite,
                    &o.only,
                    &o.assumed,
                    o.report.as_deref(),
                    o.jobs.unwrap_or_else(workers),
                );
            }
            ensure!(
                rust::run(&suite, &o.only, o.workers, o.jobs.unwrap_or_else(workers))?,
                "Tests failed against the application in Rust"
            );
            return Ok(());
        }
        "browser" => {
            ensure!(
                browser::run(
                    &suite,
                    &o.only,
                    o.browser_case.as_deref(),
                    o.workers,
                    o.report.clone()
                )?,
                "Browser tests failed, or the two applications differ"
            );
            return Ok(());
        }
        "bisect" => return bisect::run(&mut suite, o),
        "test" => {
            // Translate what changed, and keep binaries, durations and failures beside the
            // configuration.
            let home = suite.base.join(".laravel-test");
            let failures = home.join("failed.json");
            const NONE: &str = "No failed case to run again";
            let mut owed = Cases::new();
            if o.failed {
                owed = read_owed(&failures, &suite.root, &o.only)?;
                if owed.is_empty() {
                    println!("{NONE}");
                    return Ok(());
                }
                o.only = owed.keys().cloned().collect();
            }
            // First what reads the tests: without the folder, nothing here may look deleted.
            let files = suite.test_files(&o.only)?;
            prepare(&suite, o.jobs.unwrap_or_else(workers), &files)?;
            forget_deleted(&suite.root, &suite.tests, &o.only)?;
            let mut cases = Cases::new();
            if o.failed {
                let manifest = source::read_manifest(&suite.tests)?;
                (o.only, cases) = to_run(owed, &manifest, &suite.excluded()?);
                // An empty selection would be the whole suite.
                if o.only.is_empty() {
                    println!("{NONE}");
                    return Ok(());
                }
            }
            if chosen && !drop_idle(&suite, &mut o.only)? || !take_part(&suite, &mut o)? {
                return Ok(());
            }
            fs::create_dir_all(&home)?;
            o.output.get_or_insert_with(|| home.join("out"));
            o.cache.get_or_insert_with(|| home.join("cache"));
            o.timings.get_or_insert_with(|| home.join("timings.json"));
            o.failures = Some(failures);
            // Without a test, the run would boot the application to say nothing.
            if !suite.has_tests(&o.only)? {
                let missing = untranslated(&suite, &o.only)?;
                ensure!(
                    missing.is_empty(),
                    "Nothing ran: these tests could not be translated\n- {}",
                    missing.join("\n- ")
                );
                println!(
                    "Nothing to run: every test here is skipped or in a group that phpunit.xml leaves out"
                );
                return Ok(());
            }
            suite.plan(&o.only, &cases)?;
            o.cases = cases;
        }
        _ => {
            if chosen && !drop_idle(&suite, &mut o.only)? || !take_part(&suite, &mut o)? {
                return Ok(());
            }
            suite.plan(&o.only, &Cases::new())?
        }
    }
    let output = o
        .output
        .clone()
        .context("Set --output to a directory for the binaries")?;
    fs::create_dir_all(&output)?;
    let output = output.canonicalize()?;
    let _lock = lock_output(&output, o.phase == "run")?;
    let jobs = o.jobs.unwrap_or_else(workers);
    let cache = o
        .cache
        .as_ref()
        .map(|c| fs::create_dir_all(c).and_then(|_| c.canonicalize()))
        .transpose()?;
    let o = Options { cache, ..o };
    let ended = match o.phase.as_str() {
        "build" => {
            Build::prepare(&suite, &output)?;
            build(&suite, &output, jobs, o.cache.clone(), None, None)?;
            return Ok(());
        }
        "run" => {
            check_built(&suite, &output)?;
            run(&suite, &o, &output, false)?
        }
        _ => {
            Build::prepare(&suite, &output)?;
            run(&suite, &o, &output, true)?
        }
    };
    let again = ended.whole && !ended.ran.owed.failed.is_empty() && o.retries > 0;
    if !(ended.success || again && retry(&mut suite, o, &output, ended)?) {
        // exit() runs no destructor, and these folders would stay.
        drop(suite);
        std::process::exit(1);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        Cases, Outcome, Owed, Ran, Suite, Temporary, Timings, broken_batches, case_env,
        case_millis, case_work, compiled, digest, ini, learn, load, memory_processes, nightwatch,
        options, parse_size, pools_for, processes, prune_cache, read_results, read_timings,
        replace, reuse, settle, to_run,
    };
    use serde_json::{Value, json};
    use std::collections::BTreeMap;
    use std::fs;
    use std::path::Path;

    /// The suite of an application with these files.
    pub(super) fn suite_of(dir: &Path, files: &[(&str, &str)]) -> Suite {
        let own = [
            (
                "laravel-testing.toml",
                "root = \"app\"\ndatabase = \"app_testing\"\n",
            ),
            ("app/bootstrap/app.php", "<?php\n"),
        ];
        for (name, text) in own.iter().chain(files) {
            let path = dir.join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        Suite::load(&dir.join("laravel-testing.toml")).unwrap()
    }

    #[test]
    fn a_path_that_leaves_the_tests_is_no_test() {
        let dir = tempfile::tempdir().unwrap();
        let suite = suite_of(
            dir.path(),
            &[
                ("app/tests/ATest.php", "<?php\n"),
                ("src/ExampleTest.php", "<?php\n"),
            ],
        );
        let select = |path: &str| suite.select(&[path.to_owned()]);
        assert_eq!(select("tests/ATest").unwrap(), ["tests/ATest.php"]);
        for outside in [
            "tests/../../src/ExampleTest.php",
            "tests/../tests/ATest.php",
        ] {
            let error = select(outside).unwrap_err().to_string();
            assert!(error.contains("is not a test file or folder of"), "{error}");
        }
    }

    #[test]
    fn only_llvm_omits_runtime_bitcode() {
        let mut llvm = super::runtime_command(false);
        let forge = super::runtime_command(true);
        assert!(llvm.iter().any(|arg| arg == "-Cembed-bitcode=no"));
        llvm.retain(|arg| arg != "-Cembed-bitcode=no");
        assert_eq!(llvm, forge);
    }

    #[test]
    fn a_test_database_says_so_in_its_name() {
        for name in [
            "app_testing",
            "app_test",
            "testing",
            "test",
            ":memory:",
            "testing.sqlite",
        ] {
            assert!(super::is_test_database(name), "{name}");
        }
        // The runner empties it.
        for name in [
            "app",
            "latest",
            "contest",
            "database.sqlite",
            "test_app",
            "",
        ] {
            assert!(!super::is_test_database(name), "{name}");
        }
    }

    #[test]
    fn a_batch_that_does_not_compile_names_its_test_files() {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("tests.rs");
        let report = json!({"files": [{"path": "tests/ATest.php"}, {"path": "tests/BTest.php"}]});
        std::fs::write(dir.path().join("report.json"), report.to_string()).unwrap();
        std::fs::write(
            &source,
            "mod f0 {\nfn a() {}\n}\nmod f1 {\nfn b() { x }\n}\n",
        )
        .unwrap();
        let errors = format!(
            "error[E0425]: cannot find value `x`\n --> {}:5:10\n",
            source.display()
        );
        assert_eq!(super::rejected(&source, &errors), ["tests/BTest.php"]);
        assert!(super::rejected(&source, "error: linking failed").is_empty());
    }

    #[test]
    fn manifest_keeps_the_translators_field_order_and_escapes_paths() {
        let dir = tempfile::tempdir().unwrap();
        let rows = BTreeMap::from([
            (
                "a\"b".to_string(),
                json!({"other": 1, "inactive": [], "cases": [], "sha256": "x", "a": true}),
            ),
            ("c".to_string(), json!({"cases": []})),
        ]);
        super::write_manifest(dir.path(), &rows).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join("manifest.json")).unwrap(),
            r#"{
"a\"b": {"sha256":"x","cases":[],"inactive":[],"other":1,"a":true},
"c": {"cases":[]}
}
"#
        );
    }

    #[test]
    fn a_deleted_test_leaves_no_translation() {
        let dir = tempfile::tempdir().unwrap();
        let (root, tests) = (dir.path().join("app"), dir.path().join("rs"));
        for folder in [root.join("tests/A"), tests.join("A"), tests.join("B")] {
            std::fs::create_dir_all(folder).unwrap();
        }
        let row = json!({"sha256": "x", "cases": [], "inactive": []});
        let manifest = [
            "tests/A/KeptTest.php",
            "tests/A/GoneTest.php",
            "tests/B/OtherTest.php",
        ]
        .map(|path| (path.to_string(), row.clone()));
        super::write_manifest(&tests, &BTreeMap::from(manifest)).unwrap();
        std::fs::write(root.join("tests/A/KeptTest.php"), "").unwrap();
        for file in ["A/KeptTest.rs", "A/GoneTest.rs", "B/OtherTest.rs"] {
            std::fs::write(tests.join(file), "").unwrap();
        }
        super::forget_deleted(&root, &tests, &["tests/A".to_string()]).unwrap();
        let left: Vec<String> = super::source::read_manifest(&tests)
            .unwrap()
            .into_keys()
            .collect();
        // The run did not select the other one.
        assert_eq!(left, ["tests/A/KeptTest.php", "tests/B/OtherTest.php"]);
        assert!(tests.join("A/KeptTest.rs").is_file() && !tests.join("A/GoneTest.rs").exists());
        assert!(tests.join("B/OtherTest.rs").is_file());
    }

    // rustc rejects two underscores together, and the batches compile with -Dwarnings.
    #[test]
    fn rustc_takes_the_name_of_every_batch() {
        let dir = tempfile::tempdir().unwrap();
        let code = dir.path().join("a.rs");
        std::fs::write(&code, "").unwrap();
        for batch in ["only--1", "only--isolated-1", "Unit-1", "root-1", "Año--2"] {
            let name = super::crate_name(batch);
            let output = std::process::Command::new("rustc")
                .args([
                    "--edition=2021",
                    "-Dwarnings",
                    "--crate-type=rlib",
                    "--crate-name",
                    &name,
                ])
                .arg("--out-dir")
                .arg(dir.path())
                .arg(&code)
                .output()
                .unwrap();
            let errors = String::from_utf8_lossy(&output.stderr);
            assert!(output.status.success(), "{batch}: {errors}");
        }
        assert_ne!(super::crate_name("only-1"), super::crate_name("only--1"));
    }

    #[test]
    fn a_line_of_rust_leads_to_its_line_of_php() {
        let rust = "mod users {\n    // it adds (SumTest.php:9)\n    pub fn it_adds() {\n        // L11: $total = 4;\n        let total = 4;\n        // L12: expect($total)->toBe(5);\n        checks\n            .to_be(5);\n    }\n    fn setup_0() {\n        php!(app);\n        ready();\n    }\n";
        let place = |line| super::php_place(rust, line, "tests/Unit/SumTest.php");
        assert_eq!(place(8), Some((12, "expect($total)->toBe(5);".to_string())));
        assert_eq!(place(5), Some((11, "$total = 4;".to_string())));
        assert_eq!(place(3), Some((9, "it adds".to_string())));
        assert_eq!(place(1), None);
        assert_eq!(place(13), None);
    }

    #[test]
    fn a_shared_setup_keeps_the_hook_line() {
        let rust =
            "fn setup_f0(app: &mut Application) {\n    // L6: $this->load();\n    load();\n}";
        assert_eq!(
            super::php_place(rust, 3, "tests/CheckTest.php"),
            Some((6, "$this->load();".to_owned()))
        );
    }

    #[test]
    fn a_generated_method_does_not_hide_the_next_steps_php_line() {
        let rust = "// it checks (CheckTest.php:2)\nfn check() {\n    let stub = php_class!(() {\n        pub fn read(this) {}\n    });\n    // L9: expect(false)->toBeTrue();\n    check();\n}";
        assert_eq!(
            super::php_place(rust, 7, "tests/CheckTest.php"),
            Some((9, "expect(false)->toBeTrue();".to_owned()))
        );
    }

    // The cache gives a library that another output compiled, with the paths of that one.
    #[test]
    fn a_place_of_another_output_is_read_in_this_one() {
        let dir = tempfile::tempdir().unwrap();
        let (old, new) = (dir.path().join("old"), dir.path().join("new"));
        let rust = |php: &str| {
            format!("// it adds (SumTest.php:9)\nfn a() {{\n    // L11: {php}\n    b();\n}}\n")
        };
        for (output, php) in [(&old, "old();"), (&new, "sum();")] {
            std::fs::create_dir_all(output.join("f0")).unwrap();
            std::fs::write(output.join("f0/tests.rs"), rust(php)).unwrap();
        }
        std::fs::write(new.join("runtime.rs"), "ready()\n").unwrap();
        let batch = new.join("f0");
        let shown = |path: std::path::PathBuf, line| {
            super::shown_place(&(path, line), "tests/SumTest.php", &batch)
        };
        let place = "  at tests/SumTest.php:11: sum();";
        assert_eq!(shown(old.join("f0/tests.rs"), 4), place);
        std::fs::remove_dir_all(&old).unwrap();
        assert_eq!(shown(old.join("f0/tests.rs"), 4), place);
        let runtime = format!("  at {}:1: ready()", new.join("runtime.rs").display());
        assert_eq!(shown(old.join("runtime.rs"), 1), runtime);
        assert_eq!(shown("/none/core.rs".into(), 3), "  at /none/core.rs:3");
    }

    #[test]
    fn the_shown_log_names_the_tests_and_shortens_the_errors_of_php() {
        let name = ("tests/SumTest.php".to_string(), "it adds".to_string());
        let mut readable = super::Readable {
            names: vec![BTreeMap::from([("case_f0_0".to_string(), name)])],
            root: "/app/".into(),
            folders: vec!["/none/batch".into()],
            batch: 7,
            failed: String::new(),
        };
        let mut line = |text: &str| readable.line(text);
        assert_eq!(line("BATCH 0"), None);
        let shown = "FAIL   0.250 s  tests/SumTest.php: it adds";
        assert_eq!(line("FAIL case_f0_0 0.250000").as_deref(), Some(shown));
        assert_eq!(
            line("AT /none/tests.rs:27").as_deref(),
            Some("  at /none/tests.rs:27")
        );
        assert_eq!(line("case_f0_0: got 4: no").as_deref(), Some("  got 4: no"));
        assert_eq!(line("Error: \"batch failed\""), None);
        assert_eq!(
            line("PASS case_f9_0 0.1").as_deref(),
            Some("PASS case_f9_0 0.1")
        );
        assert_eq!(line("anything else").as_deref(), Some("anything else"));
        let error = |message: &str| {
            json!({"type": "throwable", "class": "Error", "message": message, "file": "/app/a.php",
                "line": 3, "trace": [{"file": "/lib/b.php", "line": 4, "args": ["long"]}, {"class": "C"}]})
        };
        // The order of the keys that Octane writes.
        let text = |message| {
            error(message)
                .to_string()
                .replace(r#","type":"throwable""#, "")
        };
        let octane = |message| text(message).replacen('{', r#"{"type":"throwable","#, 1);
        assert_eq!(
            line(&octane("No")).as_deref(),
            Some("PHP: Error: No\n    at a.php:3\n    at /lib/b.php:4")
        );
        assert_eq!(line(&octane("Incomplete Octane task")), None);
    }

    #[test]
    fn lexical_paths_lose_their_dots() {
        assert_eq!(
            super::lexical(std::path::Path::new(
                "/a/backend/../backend-rust/./src/lib.rs"
            )),
            std::path::PathBuf::from("/a/backend-rust/src/lib.rs")
        );
    }

    #[test]
    fn tia_is_a_flag_among_the_paths() {
        let args: Vec<String> = ["test", "--tia", "tests/Unit", "--workers", "4"]
            .map(String::from)
            .to_vec();
        let o = options(&args).unwrap();
        assert!(o.tia);
        assert_eq!(
            (o.only, o.workers),
            (vec!["tests/Unit".to_string()], Some(4))
        );
        assert!(!options(&["run".to_string()]).unwrap().tia);
    }

    #[test]
    fn failed_goes_only_with_test() {
        let parse =
            |args: &[&str]| options(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        let o = parse(&["test", "--failed", "tests/Unit"]).unwrap();
        assert!(o.failed);
        assert_eq!(o.only, ["tests/Unit"]);
        assert!(parse(&["pipeline", "--failed"]).is_err());
        assert!(parse(&["test", "--failed", "--tia"]).is_err());
        assert!(parse(&["test", "--failed", "--tia-record"]).is_err());
    }

    #[test]
    fn a_small_run_takes_only_the_processes_it_fills() {
        // Eight cases of 40 ms do not pay for eight copies of the databases.
        assert_eq!(processes(320, 8, 8), 1);
        assert_eq!(processes(900, 8, 8), 2);
        assert_eq!(processes(60_000, 400, 8), 8);
        assert_eq!(processes(60_000, 3, 8), 3);
        assert_eq!(processes(0, 0, 8), 1);
        // Cases without a duration are not taken for short ones.
        let report = json!({"files": [{"path": "tests/ATest.php"}], "cases": [
            {"file": 0, "name": "a", "rust": "case_f0_0"}, {"file": 0, "name": "b", "rust": "case_f0_1"}]});
        let history = Timings::from([(
            "tests/ATest.php".to_string(),
            BTreeMap::from([("a".to_string(), 40)]),
        )]);
        assert_eq!(case_work(&history, &report), (2, 1_040));
        // One batch goes to one pool, which then has all the processes.
        assert_eq!(pools_for(8, 1, 2), 1);
        assert_eq!(pools_for(8, 5, 2), 2);
        assert_eq!(pools_for(7, 5, 2), 1);
    }

    #[test]
    fn in_memory_workers_stop_near_the_fastest_estimate() {
        assert_eq!(memory_processes(3_504, 40, 2), 2);
        assert_eq!(memory_processes(3_504, 40, 4), 4);
        assert_eq!(memory_processes(3_504, 40, 8), 4);
        assert_eq!(memory_processes(31_069, 2400, 4), 4);
        assert!(memory_processes(40_000, 2400, 20) < processes(40_000, 2400, 20));
        assert_eq!(memory_processes(40_000, 1, 1), 1);
    }

    #[test]
    fn a_folder_of_a_dead_run_goes_after_a_rest() {
        let root = tempfile::tempdir().unwrap();
        let make = |name: &str, alive: bool| {
            let folder = root.path().join(name);
            std::fs::create_dir(&folder).unwrap();
            alive.then(|| std::fs::File::create(folder.join(Temporary::ALIVE)).unwrap())
        };
        let running = make("suite-running", true).unwrap();
        running.lock().unwrap();
        make("suite-dead", true);
        make("suite-of-something-else", false);
        make("other-dead", true);
        let sweep = |rest| {
            Temporary::sweep(root.path(), "suite-", std::time::Duration::from_secs(rest));
            let names = std::fs::read_dir(root.path()).unwrap();
            let mut names: Vec<String> = names
                .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                .collect();
            names.sort();
            names
        };
        assert_eq!(sweep(3600).len(), 4);
        assert_eq!(
            sweep(0),
            ["other-dead", "suite-of-something-else", "suite-running"]
        );
    }

    #[test]
    fn nightwatch_is_off_unless_phpunit_xml_or_the_shell_turn_it_on() {
        let env = |phpunit: &[(&str, &str)], shell: Option<&str>| {
            let phpunit = phpunit
                .iter()
                .map(|(n, v)| (n.to_string(), v.to_string(), false));
            case_env(phpunit.collect(), Some("false".into()), |_| {
                shell.map(Into::into)
            })
        };
        let set = |value: &str| vec![("NIGHTWATCH_ENABLED".to_string(), value.into())];
        assert_eq!(env(&[], None), set("false"));
        assert_eq!(env(&[("NIGHTWATCH_ENABLED", "true")], None), set("true"));
        assert_eq!(env(&[], Some("1")), set("1"));

        let root = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| std::fs::write(root.path().join(name), text).unwrap();
        let setting = || nightwatch(root.path(), &super::Phpunit::read(root.path()).unwrap());
        assert_eq!(setting(), None);
        std::fs::create_dir_all(root.path().join("vendor/laravel/nightwatch")).unwrap();
        assert_eq!(setting().as_deref(), Some("false"));
        write(".env", "APP_NAME=x\nNIGHTWATCH_ENABLED=true\n");
        assert_eq!(setting(), None);
        write(".env.testing", "# NIGHTWATCH_ENABLED=true\n");
        assert_eq!(setting().as_deref(), Some("false"));
        write(
            "phpunit.xml",
            r#"<php><server name="NIGHTWATCH_ENABLED" value="true"/></php>"#,
        );
        assert_eq!(setting().as_deref(), Some("true"));
    }

    #[test]
    fn only_application_tests_belong_to_the_suite() {
        assert!(super::is_test("tests/Feature/InvoiceTest.php"));
        assert!(!super::is_test("app/Models/BloodTest.php"));
        assert!(!super::is_test("tests/Browser/InvoiceTest.php"));
    }

    #[test]
    fn a_short_run_leaves_opcache_off_unless_the_project_sets_it() {
        let none = BTreeMap::new();
        assert_eq!(ini(&none, 2_000)["opcache.enable_cli"], "0");
        assert_eq!(ini(&none, 60_000)["opcache.jit"], "tracing");
        assert!(!ini(&none, 60_000).contains_key("opcache.enable_cli"));
        for millis in [2_000, 60_000] {
            assert_eq!(ini(&none, millis)["pcov.enabled"], "0");
        }
        let covered = BTreeMap::from([("pcov.enabled".to_string(), "1".to_string())]);
        assert_eq!(ini(&covered, 60_000)["pcov.enabled"], "1");
        let set = BTreeMap::from([("opcache.enable_cli".to_string(), "1".to_string())]);
        assert_eq!(ini(&set, 2_000)["opcache.enable_cli"], "1");
        // Only `suite test`, which has a folder for it, keeps what it compiles.
        let home = tempfile::tempdir().unwrap();
        let kept = Some(home.path().join("compiled"));
        assert_eq!(compiled(&none, 2_000, home.path()), kept);
        assert_eq!(compiled(&none, 60_000, home.path()), None);
        assert_eq!(compiled(&set, 2_000, home.path()), None);
        assert_eq!(compiled(&none, 2_000, &home.path().join("none")), None);
    }

    fn manifest(files: &[(&str, &[&str])]) -> BTreeMap<String, Value> {
        let row = |names: &[&str]| {
            let cases: Vec<Value> = names
                .iter()
                .map(|name| json!(["test", name, "none"]))
                .collect();
            json!({ "cases": cases })
        };
        let rows = files
            .iter()
            .map(|(file, names)| (file.to_string(), row(names)));
        rows.collect()
    }

    fn named(files: &[(&str, &[&str])]) -> Cases {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        let rows = files
            .iter()
            .map(|(file, list)| (file.to_string(), names(list)));
        rows.collect()
    }

    // A duration belongs to its case: it serves any batch that has the case, whatever its other
    // files, and a case without one counts as the longest.
    #[test]
    fn a_duration_follows_its_case_to_another_batch() {
        let history: Timings =
            serde_json::from_value(json!({"tests/A.php": {"one": 5, "two": 90}})).unwrap();
        let report = |cases: Value| json!({"files": [{"path": "tests/B.php"}, {"path": "tests/A.php"}], "cases": cases});
        let known = report(json!([
            {"file": 0, "name": "one", "rust": "case_f0_0"},
            {"file": 1, "name": "two", "rust": "case_f1_1"},
            {"file": 1, "name": "one", "rust": "case_f1_0"},
        ]));
        assert_eq!(case_millis(&history, &known), Some((vec![90, 90, 5], 2)));
        let new = report(json!([{"file": 0, "name": "one", "rust": "case_f0_0"}]));
        assert_eq!(case_millis(&history, &new), None);
    }

    #[test]
    fn learns_the_cases_that_ran_and_forgets_the_ones_that_left() {
        let history = timings(
            json!({"tests/A.php": {"one": 5, "gone": 7}, "tests/B.php": {"one": 1}, "tests/Gone.php": {"one": 2}}),
        );
        let learned = timings(json!({"tests/A.php": {"two": 9}, "tests/B.php": {"one": 3}}));
        let manifest = manifest(&[("tests/A.php", &["one", "two"]), ("tests/B.php", &["one"])]);
        assert_eq!(
            learn(history, learned, &Cases::new(), &manifest),
            timings(json!({"tests/A.php": {"one": 5, "two": 9}, "tests/B.php": {"one": 3}}))
        );
    }

    fn timings(value: Value) -> Timings {
        serde_json::from_value(value).unwrap()
    }

    #[test]
    fn names_the_batches_whose_php_broke_without_a_failed_case() {
        let queue = tempfile::tempdir().unwrap();
        for index in [0, 2] {
            std::fs::write(queue.path().join(format!("{index}.time.broken")), "").unwrap();
        }
        let batches = ["out/A-1", "out/B-1", "out/C-1"].map(std::path::PathBuf::from);
        let outcome = Outcome {
            failed: vec![(0, "case_f0_0".into())],
            ..Outcome::default()
        };
        assert_eq!(broken_batches(&batches, queue.path(), &outcome), ["C-1"]);
    }

    #[test]
    fn a_skip_does_not_replace_a_duration() {
        let manifest = manifest(&[("tests/A.php", &["one", "two"])]);
        let skipped = named(&[("tests/A.php", &["one", "two"])]);
        assert_eq!(
            learn(
                timings(json!({"tests/A.php": {"one": 900}})),
                timings(json!({"tests/A.php": {"one": 0, "two": 1}})),
                &skipped,
                &manifest
            ),
            timings(json!({"tests/A.php": {"one": 900, "two": 1}}))
        );
    }

    #[test]
    fn runs_that_end_together_keep_what_each_one_writes() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("failed.json");
        std::thread::scope(|scope| {
            for thread in 0..8 {
                let path = &path;
                scope.spawn(move || {
                    for n in 0..10 {
                        replace(path, || {
                            let mut cases: Cases = load(path)?;
                            cases.insert(format!("tests/{thread}-{n}.php"), Default::default());
                            Ok(cases)
                        })
                        .unwrap();
                    }
                });
            }
        });
        assert_eq!(load::<Cases>(&path).unwrap().len(), 80);
        // A change that fails leaves the file as it was.
        assert!(replace(&path, || -> anyhow::Result<Cases> { anyhow::bail!("no") }).is_err());
        assert_eq!(load::<Cases>(&path).unwrap().len(), 80);
    }

    #[test]
    fn starts_over_a_timing_profile_of_another_version() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("timings.json");
        std::fs::write(&path, r#"{"Feature-1":["abc",[1,2]]}"#).unwrap();
        assert!(read_timings(Some(&path)).is_empty());
        std::fs::write(&path, r#"{"tests/A.php":{"one":1}}"#).unwrap();
        assert_eq!(read_timings(Some(&path))["tests/A.php"]["one"], 1);
        assert!(read_timings(None).is_empty());
    }

    #[test]
    fn only_a_permutation_of_the_plan_is_complete() {
        // A and B have the same local ID in different batches. C is unplanned.
        // Compare the reader with a two-case oracle for all traces of length 0..=3.
        let dir = tempfile::tempdir().unwrap();
        for len in 0..=3 {
            for mut code in 0..9_usize.pow(len) {
                let mut trace = [String::new(), String::new()];
                let mut ids = Vec::new();
                for _ in 0..len {
                    let event = code % 9;
                    code /= 9;
                    let state = ["PASS", "SKIP", "FAIL"][event % 3];
                    let batch = event / 3;
                    ids.push(batch);
                    let case = if batch == 2 { "case_unknown" } else { "case_a" };
                    trace[batch % 2].push_str(&format!("{state} {case} 0.1\n"));
                }
                for (i, records) in trace.iter().enumerate() {
                    std::fs::write(dir.path().join(format!("{i}.results")), records).unwrap();
                }
                let batch = BTreeMap::from([("case_a".into(), (String::new(), String::new()))]);
                let complete = read_results(dir.path(), 2)
                    .and_then(|o| o.check(vec![batch.clone(), batch]))
                    .unwrap_or(false);
                assert_eq!(complete, ids == [0, 1] || ids == [1, 0], "{trace:?}");
            }
        }
    }

    #[test]
    fn reads_the_durations_of_passed_and_skipped_cases() {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("1.results");
        std::fs::write(
            &log,
            "PASS case_f0_0 0.012000\nSKIP case_f0_1 0.001000\nFAIL case_f0_2 0.500000\tAT a file.rs:12\n",
        )
        .unwrap();
        let outcome = read_results(dir.path(), 2).unwrap();
        assert_eq!((outcome.passed, outcome.skipped), (1, 1));
        assert_eq!(outcome.failed, [(1, "case_f0_2".to_string())]);
        assert_eq!(outcome.places[&outcome.failed[0]], ("a file.rs".into(), 12));
        let times: Vec<_> = outcome.times[&1]
            .iter()
            .map(|(k, v)| (k.as_str(), *v))
            .collect();
        assert_eq!(times, [("case_f0_0", 12), ("case_f0_1", 1)]);
        assert!(outcome.skips[&1].iter().eq(["case_f0_1"]));
    }

    #[test]
    fn diagnostics_cannot_replace_a_missing_verdict() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("cases.log"),
            b"\xff\xfe\nBATCH 0\nPASS case_a 0.1\nFAIL case_b 0.5\n",
        )
        .unwrap();
        let outcome = read_results(dir.path(), 1).unwrap();
        assert_eq!(outcome.passed, 0);
        assert!(outcome.failed.is_empty());
        std::fs::write(
            dir.path().join("0.results"),
            b"PASS case_a 0.1\nFAIL case_b 0.2\tAT \xe2",
        )
        .unwrap();
        let outcome = read_results(dir.path(), 1).unwrap();
        assert_eq!(outcome.passed, 1);
        let batch = BTreeMap::from([("case_a".into(), (String::new(), String::new()))]);
        assert!(!outcome.check(vec![batch]).unwrap());
        for record in ["PASS case_a NaN\n", "BATCH 0\n", "FAIL case_a\n"] {
            std::fs::write(dir.path().join("0.results"), record).unwrap();
            assert!(read_results(dir.path(), 1).is_err(), "{record}");
        }
    }

    // A folder with the test files of `manifest`, where cases can be owed.
    fn application(manifest: &BTreeMap<String, Value>) -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("tests")).unwrap();
        for file in manifest.keys() {
            std::fs::write(dir.path().join(file), "").unwrap();
        }
        dir
    }

    fn files(names: &[&str]) -> std::collections::BTreeSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_failed_case_stays_until_it_passes() {
        let manifest = manifest(&[
            ("tests/A.php", &["one", "two", "new"]),
            ("tests/B.php", &["one"]),
        ]);
        let dir = application(&manifest);
        let before = Owed {
            failed: named(&[
                ("tests/A.php", &["one", "two", "renamed"]),
                ("tests/B.php", &["one"]),
                ("tests/Gone.php", &["one"]),
            ]),
            ..Default::default()
        };
        // B did not run, so its failure stays; the case A no longer has goes. A skip changes nothing.
        let ran = Ran {
            files: files(&["tests/A.php"]),
            passed: named(&[("tests/A.php", &["one"])]),
            skipped: named(&[("tests/A.php", &["two"])]),
            owed: Owed {
                failed: named(&[("tests/A.php", &["new"])]),
                ..Default::default()
            },
            ..Default::default()
        };
        let after = settle(before, &ran, dir.path(), &manifest);
        assert_eq!(
            after.failed,
            named(&[("tests/A.php", &["new", "two"]), ("tests/B.php", &["one"])])
        );
        let ran = Ran {
            files: files(&["tests/A.php", "tests/B.php"]),
            passed: named(&[("tests/A.php", &["new", "two"]), ("tests/B.php", &["one"])]),
            ..Default::default()
        };
        assert_eq!(settle(after, &ran, dir.path(), &manifest), Owed::default());
    }

    #[test]
    fn a_case_that_did_not_run_stays_until_it_passes_or_is_skipped() {
        let manifest = manifest(&[("tests/A.php", &["one", "two", "three"])]);
        let dir = application(&manifest);
        let before = Owed {
            failed: named(&[("tests/A.php", &["one"])]),
            ..Default::default()
        };
        // No pool took the batch. The case that had failed is still owed as a failure.
        let ran = Ran {
            owed: Owed {
                not_run: named(&[("tests/A.php", &["one", "two", "three"])]),
                ..Default::default()
            },
            ..Default::default()
        };
        let after = settle(before, &ran, dir.path(), &manifest);
        assert_eq!(after.failed, named(&[("tests/A.php", &["one"])]));
        assert_eq!(after.not_run, named(&[("tests/A.php", &["three", "two"])]));
        let ran = Ran {
            files: files(&["tests/A.php"]),
            passed: named(&[("tests/A.php", &["two"])]),
            skipped: named(&[("tests/A.php", &["one", "three"])]),
            ..Default::default()
        };
        let after = settle(after, &ran, dir.path(), &manifest);
        assert_eq!(after.failed, named(&[("tests/A.php", &["one"])]));
        assert!(after.not_run.is_empty());
    }

    // Its only case is now skipped statically: the file ran, with no active case.
    #[test]
    fn a_case_its_file_no_longer_runs_is_not_owed() {
        let manifest = manifest(&[("tests/A.php", &[])]);
        let dir = application(&manifest);
        let before = Owed {
            failed: named(&[("tests/A.php", &["one"])]),
            ..Default::default()
        };
        let ran = Ran {
            files: files(&["tests/A.php"]),
            ..Default::default()
        };
        assert_eq!(settle(before, &ran, dir.path(), &manifest), Owed::default());
    }

    #[test]
    fn chooses_what_to_run_again() {
        let manifest = manifest(&[
            ("tests/A.php", &["one"]),
            ("tests/B.php", &["one", "two"]),
            ("tests/C.php", &["one", "load"]),
            ("tests/D.php", &["load"]),
        ]);
        let excluded = BTreeMap::from([
            ("tests/C.php".to_string(), vec!["load".to_string()]),
            ("tests/D.php".to_string(), vec!["load".to_string()]),
        ]);
        let run = |owed: &[(&str, &[&str])]| to_run(named(owed), &manifest, &excluded);
        // A renamed case runs its whole file; the others run alone.
        assert_eq!(
            run(&[("tests/A.php", &["old name"]), ("tests/B.php", &["two"])]),
            (
                vec!["tests/A.php".to_string(), "tests/B.php".to_string()],
                named(&[("tests/B.php", &["two"])])
            )
        );
        // An excluded case does not run, nor a file that has only excluded ones.
        assert_eq!(
            run(&[("tests/C.php", &["load"]), ("tests/D.php", &["old name"])]),
            (Vec::new(), Cases::new())
        );
        assert_eq!(
            run(&[("tests/C.php", &["load", "one"])]).1,
            named(&[("tests/C.php", &["one"])])
        );
        assert_eq!(run(&[("tests/C.php", &["old name"])]).0, ["tests/C.php"]);
    }

    #[test]
    fn reads_the_cache_size_limit() {
        assert_eq!(parse_size("20G"), Some(20 << 30));
        assert_eq!(parse_size(" 512m "), Some(512 << 20));
        assert_eq!(parse_size("1000"), Some(1000));
        assert_eq!(parse_size("0"), Some(0));
        assert_eq!(parse_size("lots"), None);
        assert_eq!(parse_size(""), None);
    }

    // Over its limit the cache loses the entries used least recently, never one this run used,
    // nor one another run is still writing; a laravel_tia build goes after two weeks unused.
    #[test]
    fn prunes_the_cache_down_to_its_limit() {
        use std::time::{Duration, SystemTime};
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        let entry = |name: &str, bytes: usize, ago: u64| {
            let path = cache.join(name);
            std::fs::create_dir_all(&path).unwrap();
            std::fs::write(path.join("run"), vec![0u8; bytes]).unwrap();
            let stamp = std::fs::File::create(path.join("stamp")).unwrap();
            stamp
                .set_modified(SystemTime::now() - Duration::from_secs(ago))
                .unwrap();
        };
        let key = |c: char| c.to_string().repeat(32);
        entry(&key('a'), 1000, 3 * 3600);
        entry(&key('b'), 1000, 2 * 3600);
        entry(&key('c'), 1000, 3600);
        entry(&key('d'), 1000, 0);
        entry(&key('e'), 1000, 20 * 24 * 3600);
        std::fs::create_dir_all(cache.join(key('f'))).unwrap();
        std::fs::write(cache.join(key('f')).join("run"), vec![0u8; 5000]).unwrap();
        let old = cache.join("tia/0123456789abcdef");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::File::create(old.join("used"))
            .unwrap()
            .set_modified(SystemTime::now() - Duration::from_secs(20 * 24 * 3600))
            .unwrap();
        let new = cache.join("tia/fedcba9876543210");
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("used"), b"").unwrap();
        // What the folder had before it was given as the cache.
        let others = ["app", ".git", "vendor", "tia/src"].map(|name| {
            entry(name, 1000, 20 * 24 * 3600);
            let used = std::fs::File::create(cache.join(name).join("used")).unwrap();
            used.set_modified(SystemTime::now() - Duration::from_secs(20 * 24 * 3600))
                .unwrap();
            cache.join(name).join("run")
        });
        prune_cache(cache, SystemTime::now() - Duration::from_secs(60), 2500);
        let left = |c: char| cache.join(key(c)).exists();
        assert_eq!(
            ['a', 'b', 'c', 'd', 'e', 'f'].map(left),
            [false, false, true, true, false, true]
        );
        assert!(!old.exists() && new.exists());
        // The entries this run used stay even over the limit.
        prune_cache(cache, SystemTime::now() - Duration::from_secs(7200), 0);
        assert_eq!(['c', 'd', 'f'].map(left), [true, true, true]);
        prune_cache(cache, SystemTime::now() - Duration::from_secs(60), 1);
        assert_eq!(['c', 'd'].map(left), [false, true]);
        assert!(others.iter().all(|file| file.exists()));
    }

    // Two runs share the cache of a machine: the pruning of one can remove the entry that the
    // other is taking. That run compiles it again instead of failing.
    #[test]
    fn an_entry_removed_while_it_is_taken_is_a_miss() {
        use std::time::SystemTime;
        let dir = tempfile::tempdir().unwrap();
        let (cache, binary) = (dir.path().join("cache"), dir.path().join("binary"));
        let key = "a".repeat(64);
        let entry = cache.join(&key[..32]);
        let (mut taken, mut missed) = (0, 0);
        for round in 0..200 {
            std::fs::create_dir_all(&entry).unwrap();
            std::fs::write(entry.join("run"), vec![1u8; 200_000]).unwrap();
            let sum = digest(&entry.join("run")).unwrap();
            std::fs::write(entry.join("stamp"), format!("{key} {sum}\n")).unwrap();
            let _ = std::fs::remove_file(&binary);
            std::thread::scope(|scope| {
                scope.spawn(|| {
                    std::thread::sleep(std::time::Duration::from_micros(round * 20));
                    prune_cache(
                        &cache,
                        SystemTime::now() + std::time::Duration::from_secs(60),
                        1,
                    );
                });
                match reuse(&entry, &key, &binary) {
                    Some(found) => {
                        assert_eq!((&found, digest(&binary).unwrap()), (&sum, sum.clone()));
                        taken += 1;
                    }
                    None => missed += 1,
                }
            });
        }
        assert_eq!(taken + missed, 200);
    }

    // A library is compressed in the cache, and comes out as it was. A damaged one is a miss.
    #[test]
    fn a_library_of_the_cache_comes_out_as_it_was() {
        use super::{COMPRESSED, compress, size};
        let dir = tempfile::tempdir().unwrap();
        let (library, taken) = (dir.path().join("lib.rlib"), dir.path().join("taken.rlib"));
        std::fs::write(&library, "the same words. ".repeat(10_000)).unwrap();
        let (key, sum) = ("a".repeat(64), digest(&library).unwrap());
        let entry = dir.path().join("entry");
        std::fs::create_dir(&entry).unwrap();
        compress(&library, &entry.join(COMPRESSED)).unwrap();
        std::fs::write(entry.join("stamp"), format!("{key} {sum}\n")).unwrap();
        assert!(size(&entry) < size(&library) / 10);
        assert_eq!(reuse(&entry, &key, &taken), Some(sum.clone()));
        assert_eq!(digest(&taken).unwrap(), sum);
        let half = std::fs::read(entry.join(COMPRESSED)).unwrap();
        std::fs::write(entry.join(COMPRESSED), &half[..half.len() / 2]).unwrap();
        assert_eq!(reuse(&entry, &key, &taken), None);
        // As the versions before wrote it.
        std::fs::copy(&library, entry.join("run")).unwrap();
        assert_eq!(reuse(&entry, &key, &taken), Some(sum));
    }

    // Several runs compile the same library at once.
    #[test]
    fn runs_that_write_the_same_entry_do_not_fail() {
        use super::publish;
        let dir = tempfile::tempdir().unwrap();
        let library = dir.path().join("lib.rlib");
        std::fs::write(&library, "the same words. ".repeat(50_000)).unwrap();
        let (key, sum) = ("a".repeat(64), digest(&library).unwrap());
        let (cache, stamp) = (dir.path().join("cache"), format!("{key} {sum}\n"));
        let entry = cache.join(&key[..32]);
        std::thread::scope(|scope| {
            for run in 0..4 {
                let (library, entry, stamp, key) = (&library, &entry, &stamp, &key);
                let taken = dir.path().join(format!("taken-{run}.rlib"));
                scope.spawn(move || {
                    for _ in 0..30 {
                        publish(library, entry, stamp).unwrap();
                        let found = reuse(entry, key, &taken);
                        assert!(found.is_none_or(|found| found == digest(library).unwrap()));
                    }
                });
            }
        });
        assert_eq!(
            reuse(&entry, &key, &dir.path().join("taken.rlib")),
            Some(sum)
        );
        assert_eq!(std::fs::read_dir(&cache).unwrap().count(), 1);
    }

    // The configuration a cached boot serves already lists bootstrap/providers.php. An application
    // that marks its configuration as not cached must not merge them into it again: the provider
    // manifest would never match, and each case's boot would write it again.
    #[test]
    fn a_cached_boot_does_not_merge_the_providers_again() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("app");
        std::fs::create_dir_all(base.join("bootstrap/cache")).unwrap();
        std::fs::create_dir(dir.path().join("temporary")).unwrap();
        let settings = serde_json::json!({"root": base, "database": "app_test", "databases": ["app_test"], "workers": 1,
            "pools": 1, "memory": "512M", "ini": {}, "reuse_postgres": false, "parallel_prepare": false, "cached_boot": true,
            "fresh": [], "limits": [], "shared": ["tests/"], "unprepared": false, "isolated": "fork",
            "template": null});
        std::fs::write(dir.path().join("suite.json"), settings.to_string()).unwrap();
        let script = r#"<?php
use Illuminate\Events\EventServiceProvider;
use Illuminate\Foundation\Application;
use Illuminate\Foundation\Bootstrap\LoadConfiguration;
use Illuminate\Foundation\Bootstrap\RegisterProviders;
use Illuminate\Foundation\Testing\CachedState;
require $argv[1];
require $argv[2];
CachedState::$cachedConfig = ['app'=>['providers'=>[EventServiceProvider::class]]];
RegisterProviders::merge([EventServiceProvider::class]);
PestRustUnit\Suite::useCachedBoot();
$app = new Application($argv[3]);
$app->afterBootstrapping(LoadConfiguration::class,static fn(Application $app)=>$app->instance('config_loaded_from_cache',false));
$app->bootstrapWith([LoadConfiguration::class,RegisterProviders::class]);
echo json_encode($app['config']['app.providers']);
"#;
        std::fs::write(dir.path().join("check.php"), script).unwrap();
        let output = std::process::Command::new("php")
            .arg(dir.path().join("check.php"))
            .arg(root.join("php/vendor/autoload.php"))
            .arg(root.join("migration/runner/suite.php"))
            .arg(&base)
            .env("UNIT_SUITE", dir.path().join("suite.json"))
            .env("UNIT_SUITE_TEMP", dir.path().join("temporary"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            r#"["Illuminate\\Events\\EventServiceProvider"]"#
        );
    }

    // Laravel does not load the route files of an application with cached routes. The cases of one whose
    // route files register anything else, such as a Route::bind(), load them, as Pest does.
    #[test]
    fn route_files_that_register_more_than_routes_are_not_cached() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let boot = |routes: &str| {
            let dir = tempfile::tempdir().unwrap();
            let base = dir.path().join("app");
            for folder in ["app", "bootstrap/cache", "config", "routes", "storage/logs"] {
                std::fs::create_dir_all(base.join(folder)).unwrap();
            }
            std::fs::create_dir(dir.path().join("temporary")).unwrap();
            let settings = serde_json::json!({"root": base, "database": "app_test", "databases": ["app_test"], "workers": 1,
                "pools": 1, "memory": "512M", "ini": {}, "reuse_postgres": false, "parallel_prepare": false, "cached_boot": true,
                "fresh": [], "limits": [], "shared": ["tests/"], "unprepared": false, "isolated": "fork",
                "template": null});
            std::fs::write(dir.path().join("suite.json"), settings.to_string()).unwrap();
            std::fs::write(
                base.join("bootstrap/app.php"),
                "<?php\nuse Illuminate\\Support\\Facades\\Route;\nreturn Illuminate\\Foundation\\Application::configure(dirname(__DIR__))\n    ->withRouting(web: __DIR__.'/../routes/web.php')\n    ->booted(fn () => Route::bind('team', fn ($value) => $value))->withMiddleware()->withExceptions()->create();\n",
            )
            .unwrap();
            std::fs::write(
                base.join("composer.json"),
                r#"{"autoload": {"psr-4": {"App\\": "app/"}}}"#,
            )
            .unwrap();
            std::fs::write(
                base.join("routes/web.php"),
                format!("<?php\nuse Illuminate\\Support\\Facades\\{{RateLimiter, Route}};\nRoute::get('/posts/{{post}}', [App\\Posts::class, 'show'])->name('posts');\n{routes}\n"),
            )
            .unwrap();
            let script = r#"<?php
use Illuminate\Contracts\Console\Kernel;
use Illuminate\Foundation\Testing\CachedState;
require $argv[1];
require $argv[2];
$app = require $argv[3].'/bootstrap/app.php';
$app->make(Kernel::class)->bootstrap();
PestRustUnit\Suite::compileBoot($app);
echo CachedState::$cachedRoutes===null ? 'loaded' : 'cached';
"#;
            std::fs::write(dir.path().join("check.php"), script).unwrap();
            let output = std::process::Command::new("php")
                .arg(dir.path().join("check.php"))
                .arg(root.join("php/vendor/autoload.php"))
                .arg(root.join("migration/runner/suite.php"))
                .arg(&base)
                .env("APP_ENV", "testing")
                .env("UNIT_SUITE", dir.path().join("suite.json"))
                .env("UNIT_SUITE_TEMP", dir.path().join("temporary"))
                .output()
                .unwrap();
            let errors = String::from_utf8_lossy(&output.stderr).to_string();
            assert!(output.status.success(), "{errors}");
            (
                String::from_utf8_lossy(&output.stdout).to_string(),
                errors.trim().to_owned(),
            )
        };
        // A Route::pattern() goes into each route, and what a provider binds stays: neither is lost.
        assert_eq!(boot(""), ("cached".into(), String::new()));
        for (code, name) in [
            (
                "Route::bind('post', fn ($value) => abort(404));",
                "Route::bind post",
            ),
            (
                "Route::model('post', App\\Post::class);",
                "Route::bind post",
            ),
            (
                "Route::aliasMiddleware('own', App\\Own::class);",
                "middleware own",
            ),
            (
                "RateLimiter::for('posts', fn () => null);",
                "RateLimiter::for posts",
            ),
        ] {
            let (state, note) = boot(code);
            assert_eq!(state, "loaded", "{code}");
            assert_eq!(
                note,
                format!("Routes are not cached: the route files also register {name}"),
                "{code}"
            );
        }
    }

    // Routes that share a name, as an application's routes do once per domain, still compile; a
    // request matches the same route and the name finds the first, as without the cache.
    #[test]
    fn routes_that_share_a_name_compile_as_they_match() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = tempfile::tempdir().unwrap();
        let script = r#"<?php
use Illuminate\Container\Container;
use Illuminate\Events\Dispatcher;
use Illuminate\Http\Request;
use Illuminate\Routing\CompiledRouteCollection;
use Illuminate\Routing\Router;
require $argv[1];
require $argv[2];
$container = new Container;
$router = new Router(new Dispatcher($container),$container);
foreach (['one.test','two.test'] as $domain) $router->domain($domain)->get('/home',fn()=>$domain)->name('home');
$router->get('/other',fn()=>'other')->name('solo');
$compile = new ReflectionMethod(PestRustUnit\Suite::class,'compileRoutes');
$compiled = $compile->invoke(null,$router->getRoutes());
$cached = (new CompiledRouteCollection($compiled['compiled'],$compiled['attributes']))->setRouter($router)->setContainer($container);
$out = [];
foreach (['one.test','two.test'] as $domain) {
    $route = $cached->match(Request::create("http://$domain/home"));
    $out[] = $route->getName().'@'.$route->getDomain();
}
$out[] = $cached->getByName('home')->getDomain();
$out[] = $router->getRoutes()->getByName('home')->getDomain();
$out[] = $cached->match(Request::create('http://x.test/other'))->getName();
echo implode(' ',$out);
"#;
        std::fs::write(dir.path().join("check.php"), script).unwrap();
        let output = std::process::Command::new("php")
            .arg(dir.path().join("check.php"))
            .arg(root.join("php/vendor/autoload.php"))
            .arg(root.join("migration/runner/suite.php"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "home@one.test home@two.test one.test one.test solo"
        );
    }

    // The fingerprint of [template] covers what the build loaded: a change there builds again, and
    // nothing else does.
    #[cfg(unix)]
    #[test]
    fn the_template_is_kept_until_what_built_it_changes() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path().canonicalize().unwrap();
        let base = dir.join("repo/app");
        for folder in [
            "database/migrations",
            "app",
            "config",
            "module/migrations",
            "vendor",
        ] {
            std::fs::create_dir_all(base.join(folder)).unwrap();
        }
        std::fs::create_dir_all(dir.join("repo/package")).unwrap();
        std::fs::create_dir(dir.join("temporary")).unwrap();
        // Laravel finds the migrations of a linked folder, and nothing loads a schema dump.
        std::fs::create_dir(dir.join("repo/shared")).unwrap();
        std::os::unix::fs::symlink(dir.join("repo/shared"), base.join("database/shared")).unwrap();
        std::os::unix::fs::symlink(dir.join("gone"), base.join("database/broken")).unwrap();
        for file in [
            "app/Seeded.php",
            "app/Other.php",
            "vendor/lib.php",
            "../package/Shared.php",
            "database/migrations/a's.php",
        ] {
            std::fs::write(base.join(file), "<?php // 1").unwrap();
        }
        let settings = serde_json::json!({"root": base, "database": "app_test", "databases": ["app_test"], "workers": 1,
            "pools": 1, "memory": "512M", "ini": {}, "reuse_postgres": false, "parallel_prepare": false, "cached_boot": true,
            "fresh": [], "limits": [], "shared": ["tests/"], "unprepared": false, "isolated": "fork",
            "template": {"seed": false, "seeder": null, "paths": [], "env": {}}});
        std::fs::write(dir.join("suite.json"), settings.to_string()).unwrap();
        // A connection that only keeps the comment of the database, as PostgreSQL does.
        let script = r#"<?php
require $argv[1];
require $argv[2];
$base = $argv[3];
$connection = new class {
    public ?string $comment = null;
    public function getDatabaseName() { return 'app_test'; }
    public function getDriverName() { return 'pgsql'; }
    public function scalar() { return $this->comment; }
    public function statement(string $sql) {
        if (!preg_match('/^comment on database "app_test" is (null|\'(.*)\')$/D',$sql,$m)) throw new LogicException($sql);
        $this->comment = isset($m[2]) ? str_replace("''","'",$m[2]) : null;
    }
};
$app = new Illuminate\Foundation\Application($base);
$app->instance('db',new class($connection) { public function __construct(private $c) {} public function connection() { return $this->c; } });
$app->instance('migrator',new class($base) { public function __construct(private $b) {} public function paths() { return [$this->b.'/module/migrations']; } });
$run = static function (string $key='') use ($app,$base): string {
    // Each call models a new request started after the edits, even within one second.
    $_SERVER['REQUEST_TIME'] = time()+1;
    $build = static function () use ($base): void { foreach (['/app/Seeded.php','/vendor/lib.php','/../package/Shared.php'] as $file) require_once $base.$file; };
    return PestRustUnit\Suite::freshTemplate($app,$build,null,$key,['extra.json']) ? 'built' : 'kept';
};
$out = [$run(),$run()];
foreach (['app/Other.php','vendor/lib.php','app/Seeded.php','../package/Shared.php','database/migrations/b.php','module/migrations/c.php','extra.json','.env.testing','config/added.php','../shared/schema.sql'] as $file) {
    file_put_contents("$base/$file",'<?php // 2');
    $out[] = $file.' '.$run().' '.$run();
}
$out[] = 'key '.$run('other').' '.$run('other');
echo implode("\n",$out);
"#;
        std::fs::write(dir.join("check.php"), script).unwrap();
        let output = std::process::Command::new("php")
            .arg(dir.join("check.php"))
            .arg(root.join("php/vendor/autoload.php"))
            .arg(root.join("migration/runner/suite.php"))
            .arg(&base)
            .env("UNIT_SUITE", dir.join("suite.json"))
            .env("UNIT_SUITE_TEMP", dir.join("temporary"))
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            "built\nkept\napp/Other.php kept kept\nvendor/lib.php kept kept\napp/Seeded.php built kept\n\
             ../package/Shared.php built kept\ndatabase/migrations/b.php built kept\nmodule/migrations/c.php built kept\n\
             extra.json built kept\n.env.testing built kept\nconfig/added.php built kept\n\
             ../shared/schema.sql built kept\nkey built kept"
        );
    }

    // The extension is built for the PHP that runs the suite and is not taken when it cannot load.
    #[test]
    fn php_takes_only_an_extension_it_can_load() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("liblaravel_tia.so");
        std::fs::write(&file, "not a library").unwrap();
        assert!(!super::loads(&file).unwrap());
        if let Some(php_config) = super::php_config().unwrap() {
            let version = |program: &std::path::Path, args: &[&str]| {
                let output = std::process::Command::new(program)
                    .args(args)
                    .output()
                    .unwrap();
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            };
            assert_eq!(
                version(&php_config, &["--version"]),
                version(std::path::Path::new("php"), &["-r", "echo PHP_VERSION;"])
            );
        }
    }

    // A php-config of another PHP fails before the build, with what to do.
    #[cfg(unix)]
    #[test]
    fn a_php_config_of_another_php_is_told_before_the_build() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let php_config = |name: &str, version: &str| {
            let path = dir.path().join(name);
            std::fs::write(&path, format!("#!/bin/sh\necho {version}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            // A process that another test starts while the script is written has it open for writing
            // until its own exec, and Linux does not run such a file meanwhile.
            let started = std::time::Instant::now();
            while let Err(error) = std::process::Command::new(&path).output() {
                assert!(
                    error.kind() == std::io::ErrorKind::ExecutableFileBusy
                        && started.elapsed().as_secs() < 10,
                    "{error}"
                );
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            path
        };
        let php = std::process::Command::new("php")
            .args(["-r", "echo PHP_VERSION;"])
            .output()
            .unwrap();
        let php = String::from_utf8_lossy(&php.stdout).to_string();
        super::same_php(&php_config("same", &php)).unwrap();
        let other = php_config("other", "7.1.0");
        let error = super::same_php(&other).unwrap_err().to_string();
        assert!(
            error.starts_with(&format!(
                "php is {php} but {} is of PHP 7.1.0: set PHP_CONFIG",
                other.display()
            )),
            "{error}"
        );
    }

    // The laravel_tia extension reports the application's functions, never those of its vendor/ or of
    // another folder, and tells apart code that PHP compiles at the address of code it just freed.
    #[test]
    fn the_tia_extension_records_the_functions_of_the_application() {
        // The build takes php-config from PHP_CONFIG or PATH, and only the PHP it belongs to can load
        // the extension. CI has both: there a difference is an error.
        let version = |program: std::ffi::OsString, args: &[&str]| {
            let output = std::process::Command::new(program).args(args).output();
            output.map_or(String::new(), |output| {
                String::from_utf8_lossy(&output.stdout).trim().to_string()
            })
        };
        let config = std::env::var_os("PHP_CONFIG").unwrap_or_else(|| "php-config".into());
        let (headers, php) = (
            version(config, &["--version"]),
            version("php".into(), &["-r", "echo PHP_VERSION;"]),
        );
        if headers != php {
            let reason = format!("php-config is {headers:?} and php is {php:?}");
            assert!(std::env::var_os("CI").is_none(), "{reason}");
            eprintln!("Not tested: {reason}");
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let write = |name: &str, text: &str| {
            let path = dir.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        };
        write("app/bootstrap/app.php", "<?php\n");
        write("app/app/a.php", "<?php\nfunction ours() {\n}\n");
        write("app/app/a2.php", "<?php\n");
        write("app/docs/one.md", "1");
        write(
            "app/app/Docs.php",
            "<?php\nclass Docs {\n    static $text;\n    static function get() { return self::$text ??= self::load(); }\n    static function load() { return file_get_contents(__DIR__.'/../docs/one.md'); }\n}\n",
        );
        write("app/vendor/b.php", "<?php\nfunction package() {\n}\n");
        write(
            "app/vendor/sentry.php",
            "<?php\nnamespace Sentry;\nclass Frames { static function lines($file) { return new \\SplFileObject($file); } }\n",
        );
        write("app/vendor-local/c.php", "<?php\nfunction near() {\n}\n");
        write("app-other/d.php", "<?php\nfunction outside() {\n}\n");
        for n in 1..=8 {
            let text = format!("<?php\n{}", "$n = strlen('x');\n".repeat(20));
            write(&format!("app/storage/{n}.php"), &text);
        }
        write(
            "laravel-testing.toml",
            "root = \"app\"\ndatabase = \"app_test\"\n",
        );
        write(
            "check.php",
            r#"<?php
$root = $argv[1];
foreach (["$root/app/a.php","$root/app/Docs.php","$root/vendor/b.php","$root/vendor/sentry.php","$root/vendor-local/c.php","$root-other/d.php"] as $file) require $file;
$take = static function () use ($root): array {
    $lines = array_map(static fn($line)=>str_replace(["$root/","\t"],['',' '],preg_replace('/^\d+/','#',$line)),laravel_tia_take());
    sort($lines);
    return $lines;
};
laravel_tia_reset();
ours(); package(); near(); outside();
$out = [$take()];
package(); ours(); ours();
$out[] = $take();
ours();
laravel_tia_reset();
$out[] = $take();
$reads = static fn(): array => array_map(static fn($read)=>str_replace([dirname($root).'/',"\t"],['',' '],$read),laravel_tia_reads());
laravel_tia_reads();
Docs::get();
$out[] = [$reads(),count($take())];
// Kept in a static property: nothing is read, but the function that did runs.
Docs::get();
$out[] = [$reads(),count($take())];
chdir($root);
include 'app/a2.php';
file_get_contents('vendor/b.php');
file_get_contents('/etc/hosts');
file_put_contents('docs/new.md','');
$out[] = $reads();
foreach (new RecursiveIteratorIterator(new RecursiveDirectoryIterator("$root/docs",FilesystemIterator::SKIP_DOTS)) as $file) $file->isFile();
glob("$root/app/*/x.php");
file_exists("$root/none");
is_file("$root/../shared.json");
$out[] = $reads();
shell_exec('stty -a 2>/dev/null');
proc_close(proc_open(['stty','-a'],[1=>['pipe','w'],2=>['pipe','w']],$pipes));
Sentry\Frames::lines("$root/app/a.php");
$out[] = $reads();
shell_exec('true');
$out[] = $reads();
proc_close(proc_open(['true'],[],$pipes));
$out[] = $reads();
// Without opcache PHP frees the code of each file, and compiles the next one at the same address.
foreach (range(1,8) as $n) include "$root/storage/$n.php";
$out[] = count($take());
echo json_encode($out,JSON_UNESCAPED_SLASHES);
"#,
        );
        let suite = Suite::load(&dir.path().join("laravel-testing.toml")).unwrap();
        let library = suite.tia_extension(&dir.path().join("cache")).unwrap();
        let output = std::process::Command::new("php")
            .arg("-n")
            .arg("-d")
            .arg(format!("extension={}", library.display()))
            .arg(dir.path().join("check.php"))
            .arg(&suite.root)
            .env("LARAVEL_TIA_ROOT", &suite.root)
            .env("LARAVEL_TIA_REPOSITORY", suite.root.parent().unwrap())
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8_lossy(&output.stdout),
            r##"[["# app/a.php 2 3 ours","# vendor-local/c.php 2 3 near"],["#"],[],[["app/docs/one.md 2,3"],2],[[],1],[],["app/app/ ","app/docs/ ","?app/docs/new.md ","?app/docs/one.md ","?app/none ","?shared.json "],[],["* "],["* "],8]"##
        );
    }
}
