mod codegen;
mod impact;
mod migration;
mod parts;
mod plan;
mod source;
mod startup;
mod suite;
mod tia;
use anyhow::{Context, Result, ensure};
use clap::Parser;
use laravel_browser::SharedChromium;
use laravel_testing::pool::Pool;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::{
    collections::BTreeMap,
    env,
    path::{Path, PathBuf},
    process::Command,
    time::Instant,
};

#[derive(Parser)]
#[command(
    name = "cargo laravel-test",
    after_help = "Audit: audit TEST_DIRECTORY NEW_REPORT.json\nMigration: migrate SOURCE.php tests/NEW.rs\nBatch: batch TEST_DIRECTORY NEW_PREFIX [--combined PEST_ROOT [--reuse]]\nVerification: compare PEST_ROOT SOURCE.php SUITE NEW_REPORT.json\nUnit: unit-check | unit-bench NEW_DIRECTORY [--helper=FILE] TEST_DIRECTORY ...\nBrowser: browser-migrate SOURCE.php tests/NEW.rs | browser-batch TEST_DIRECTORY NEW_PREFIX\nMobile: mobile-audit E2E_TEST_DIRECTORY NEW_REPORT.json | mobile-batch E2E_TEST_DIRECTORY NEW_PREFIX [--profile FILE]"
)]
struct Args {
    #[arg(long)]
    backend: Option<String>,
    #[arg(long,value_parser=["cli","octane"],default_value="cli")]
    server: String,
    #[arg(long,value_parser=["sqlite","pgsql","mysql"],default_value="sqlite")]
    database: String,
    #[arg(long, default_value = "tenancy")]
    octane_path: PathBuf,
    #[arg(long)]
    redis: bool,
    #[arg(long, default_value_t = 500)]
    max_requests: usize,
    #[arg(long)]
    suite: Option<String>,
    #[arg(long,value_parser=["pool","isolated"])]
    php_mode: Option<String>,
    #[arg(long)]
    filter: Option<String>,
    #[arg(long)]
    parallel: bool,
    #[arg(long)]
    workers: Option<usize>,
    #[arg(long)]
    tia: bool,
    /// Reuse local test servers across rounds in this invocation.
    #[arg(long, conflicts_with = "pest")]
    reuse_pool: bool,
    /// Share Chromium between browser rounds, with a new context per test.
    #[arg(long, conflicts_with = "pest")]
    reuse_browser: bool,
    /// Start a fresh Chromium alongside the PHP pool for each browser round.
    #[arg(long, conflicts_with_all = ["pest", "reuse_browser"])]
    prewarm_browser: bool,
    /// Run again on Chrome the tests that fail on Blood Browser, and take that result.
    #[arg(long, conflicts_with = "pest")]
    retry_on_chrome: bool,
    /// One-based partition, for example 1/4.
    #[arg(long, conflicts_with = "pest")]
    shard: Option<String>,
    #[arg(long, requires = "shard")]
    history: Option<PathBuf>,
    #[arg(long, default_value_t = 1)]
    repeat: usize,
    #[arg(long)]
    report: Option<PathBuf>,
    #[arg(long, conflicts_with = "tia")]
    pest: Option<PathBuf>,
}
fn main() -> Result<()> {
    let mut args = env::args_os().collect::<Vec<_>>();
    let strings: Vec<String> = args[1..]
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if let Some(code) = parts::rustc_wrapper(&strings).or_else(|| tia::rustc_wrapper(&strings)) {
        std::process::exit(code);
    }
    if args.get(1).is_some_and(|s| s == "laravel-test") {
        args.remove(1);
    }
    if args.get(1).is_some_and(|s| s == "tia") {
        let rest: Vec<String> = args[2..]
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        std::process::exit(tia::main(&rest));
    }
    if args.get(1).is_some_and(|s| s == "suite") {
        let rest: Vec<String> = args[2..]
            .iter()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        return suite::main(&rest);
    }
    if let Some(mode) = args
        .get(1)
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix("mobile-"))
        .filter(|mode| matches!(*mode, "audit" | "batch"))
    {
        let root = tempfile::tempdir()?;
        migration::extract(root.path())?;
        let status = Command::new("node")
            .arg(root.path().join("mobile.mjs"))
            .arg(mode)
            .args(&args[2..])
            .status()
            .context("The mobile translator needs Node 22 or later")?;
        root.close()?;
        std::process::exit(status.code().unwrap_or(1));
    }
    if let Some(
        op @ ("migrate" | "models" | "compare" | "batch" | "audit" | "unit-check" | "unit-bench"
        | "unit-batch" | "unit-audit" | "unit-build" | "browser-migrate" | "browser-batch"),
    ) = args.get(1).and_then(|s| s.to_str())
    {
        let root = tempfile::tempdir()?;
        migration::extract(root.path())?;
        // Browser suites share the unified Pest translator.
        let script = op.strip_prefix("browser-").unwrap_or(op);
        let mut php = Command::new("php");
        // `models` boots the application, which usually brings the parser itself.
        if op != "models" && env::var_os("LARAVEL_TEST_PARSER_AUTOLOAD").is_none() {
            let autoload = ["vendor/autoload.php", "tenancy/vendor/autoload.php"]
                .into_iter()
                .map(PathBuf::from)
                .find(|path| path.is_file())
                .context("Install nikic/php-parser ^5 or set LARAVEL_TEST_PARSER_AUTOLOAD")?;
            php.env("LARAVEL_TEST_PARSER_AUTOLOAD", autoload.canonicalize()?);
        }
        let status = php
            .arg(root.path().join(format!("{script}.php")))
            .args(&args[2..])
            .status()?;
        root.close()?;
        std::process::exit(status.code().unwrap_or(1));
    }
    let a = Args::parse_from(args);
    let config = laravel_testing::config();
    let mut cfg = config.testing;
    if let Some(s) = a.suite {
        cfg.suite = s;
    }
    let octane = a.server == "octane";
    ensure!(
        !octane || (a.php_mode.is_none() && a.max_requests > 0),
        "Octane manages its own pool and requires positive max-requests"
    );
    ensure!(
        octane || (!a.redis && a.database == "sqlite"),
        "database and Redis require Octane"
    );
    let pooled = a
        .php_mode
        .as_deref()
        .map_or(config.php.pool, |v| v == "pool");
    let backend = a.backend.unwrap_or(cfg.backend);
    ensure!(
        matches!(backend.as_str(), "php" | "rust" | "both"),
        "invalid backend"
    );
    let threads = a.workers.unwrap_or(if cfg.parallel || a.parallel {
        cfg.workers
    } else {
        1
    });
    ensure!(
        threads > 0 && a.repeat > 0,
        "workers and repeat must be positive"
    );
    ensure!(
        !a.reuse_browser || a.repeat > 1,
        "--reuse-browser requires --repeat of at least 2"
    );
    let quick = laravel_testing::direct::is_quick().map_err(anyhow::Error::msg)?;
    ensure!(
        quick || !a.retry_on_chrome,
        "--retry-on-chrome requires LARAVEL_TEST_BROWSER=blood"
    );
    let tia = a.tia || cfg.tia;
    ensure!(
        a.pest.is_none() || (!tia && backend == "php" && a.filter.is_none()),
        "compare Pest only against the full PHP suite"
    );
    let lab = matches!(cfg.suite.as_str(), "contract" | "isolated" | "recovery");
    ensure!(
        !lab || octane || backend == "rust",
        "use --server octane for the bundled integration suites"
    );
    let start = Instant::now();
    let impact = tia.then(|| plan::prepare(&cfg.suite, lab)).transpose()?;
    let planned = impact
        .as_ref()
        .map(|plan| plan::target(plan, &cfg.suite))
        .transpose()?;
    let (exe, build) = if let Some(path) = planned.and_then(|t| t["executable"].as_str()) {
        let path = PathBuf::from(path);
        ensure!(
            path.is_absolute() && path.is_file(),
            "invalid TIA test binary"
        );
        (
            path,
            impact
                .as_ref()
                .and_then(|p| p["build_s"].as_f64())
                .unwrap_or_default(),
        )
    } else {
        let mut command = Command::new("cargo");
        // Forge is another compiler, for which cargo builds the dependencies again: only when asked.
        codegen::Rustc::select("llvm")?.cargo(&mut command);
        parts::cargo(&mut command, &cfg.suite)?;
        let output = command
            .args([
                "test",
                "--locked",
                "--no-run",
                "--message-format=json-render-diagnostics",
                "--test",
                &cfg.suite,
            ])
            .args(if lab {
                vec!["--features", "octane-lab"]
            } else {
                vec![]
            })
            .stderr(std::process::Stdio::inherit())
            .output()?;
        ensure!(output.status.success(), "build failed");
        let exe = String::from_utf8(output.stdout)?
            .lines()
            .filter_map(|s| serde_json::from_str::<Value>(s).ok())
            .find_map(|r| {
                if r["target"]["name"] == cfg.suite && r["target"]["kind"][0] == "test" {
                    r["executable"].as_str().map(PathBuf::from)
                } else {
                    None
                }
            })
            .context("missing suite binary")?;
        (exe, start.elapsed().as_secs_f64())
    };
    let listing = Command::new(&exe).arg("--list").output()?;
    ensure!(listing.status.success(), "test listing failed");
    let names = String::from_utf8(listing.stdout)?;
    let listing = Command::new(&exe).args(["--list", "--ignored"]).output()?;
    ensure!(
        listing.status.success(),
        "listing of the ignored tests failed"
    );
    let ignored = String::from_utf8(listing.stdout)?;
    let Selection {
        listed,
        mut selected,
        ignored,
    } = select(&names, &ignored, &backend, a.filter.as_deref())?;
    if !ignored.is_empty() {
        eprintln!("{} ignored: {}", ignored.len(), ignored.join(", "));
    }
    if let Some(plan) = &impact {
        let affected = plan::validate(plan, &cfg.suite, &listed)?;
        selected.retain(|name| affected.contains(*name));
        if selected.is_empty() {
            eprintln!("No affected tests for {backend}. No servers started.");
            if let Some(path) = &a.report {
                std::fs::write(
                    path,
                    serde_json::to_string_pretty(
                        &json!({"backend":backend,"tia":true,"outcome":"no_impact","success":null,"candidates":[],"runs":[],"php_pool_size":0,"build_s":build,"selection_s":(start.elapsed().as_secs_f64()-build).max(0.)}),
                    )?,
                )?;
            }
            return Ok(());
        }
    }
    if let Some(spec) = &a.shard {
        plan::shard(&mut selected, spec, a.history.as_deref())?;
    }
    let selection_s = (start.elapsed().as_secs_f64() - build).max(0.);
    eprintln!(
        "Build/check {build:.3}s, {} candidates, {threads} workers",
        selected.len()
    );
    let pool_size = if octane || pooled {
        threads.min(selected.iter().filter(|n| n.ends_with("::php")).count())
    } else {
        0
    };
    ensure!(
        pool_size == 0 || env::var_os("PHP_BASE_URL").is_none(),
        "PHP_BASE_URL cannot be used with a local pool"
    );
    let mut times = BTreeMap::<&str, Vec<f64>>::new();
    let mut success = true;
    let mut records = vec![];
    let mut retained = None;
    let mut case_times = BTreeMap::<String, Vec<f64>>::new();
    ensure!(
        !a.reuse_pool || pool_size > 0,
        "--reuse-pool requires a PHP pool or Octane"
    );
    ensure!(
        !a.prewarm_browser || pool_size > 0,
        "--prewarm-browser requires selected PHP tests and a PHP pool or Octane"
    );
    let mut browser = None;
    for round in 0..a.repeat {
        let mut order = vec!["rust-runner"];
        if a.pest.is_some() {
            order.push("pest");
        }
        if round % 2 == 1 {
            order.reverse();
        }
        for runner in order {
            let scratch = tempfile::tempdir()?;
            let junit = scratch.path().join("pest.xml");
            let timing = scratch.path().join("timing.jsonl");
            std::fs::File::create(&timing)?;
            let rust_tests = |names: &[&str]| {
                let mut c = Command::new(&exe);
                c.env("LARAVEL_TEST_TIMINGS", &timing)
                    .arg("--exact")
                    .args(names);
                c.arg(format!("--test-threads={threads}"));
                c
            };
            let mut cmd = if runner == "pest" {
                let mut c = Command::new("php");
                c.current_dir(a.pest.as_ref().unwrap())
                    .env("APP_ENV", "testing")
                    .arg("vendor/bin/pest")
                    .arg("--log-junit")
                    .arg(&junit)
                    .args(["--colors=never", "--fail-on-empty-test-suite"]);
                if threads > 1 {
                    c.arg("--parallel").arg(format!("--processes={threads}"));
                }
                c
            } else {
                rust_tests(&selected)
            };
            let t = Instant::now();
            let warm_browser = browser.is_some();
            let warm_pool = retained.is_some();
            let need_browser = (a.reuse_browser || a.prewarm_browser) && !warm_browser;
            let need_pool = runner == "rust-runner" && pool_size > 0 && !warm_pool;
            let launch =
                || startup::timed(|| SharedChromium::launch().context("starting Chromium"));
            let provision = || {
                startup::timed(|| {
                    if octane {
                        Pool::octane(
                            &a.octane_path,
                            pool_size,
                            &a.database,
                            a.redis,
                            a.max_requests,
                        )
                    } else {
                        Pool::start(&config.php, pool_size)
                    }
                })
            };
            let mut pool = retained.take();
            let mut browser_start_s = 0.;
            let mut pool_start_s = 0.;
            match (need_browser, need_pool) {
                (true, true) => {
                    let ((b, bs), (p, ps)) = startup::together(launch, provision)?;
                    browser = Some(b);
                    pool = Some(p);
                    browser_start_s = bs;
                    pool_start_s = ps;
                }
                (true, false) => {
                    let (b, bs) = launch()?;
                    browser = Some(b);
                    browser_start_s = bs;
                }
                (false, true) => {
                    let (p, ps) = provision()?;
                    pool = Some(p);
                    pool_start_s = ps;
                }
                _ => {}
            }
            let attach =
                |cmd: &mut Command, browser: &mut Option<SharedChromium>, pool: Option<&Pool>| {
                    if let Some(browser) = browser {
                        browser.attach(cmd)?;
                    }
                    cmd.env_remove("LARAVEL_TEST_POOL_DIR");
                    cmd.env_remove("CHECK_REDIS");
                    if a.redis {
                        cmd.env("CHECK_REDIS", "1");
                    }
                    if let Some(pool) = pool {
                        pool.attach(cmd);
                    }
                    anyhow::Ok(())
                };
            attach(&mut cmd, &mut browser, pool.as_ref())?;
            let startup_s = t.elapsed().as_secs_f64();
            let mut result = cmd.output()?;
            let mut passed = told(&result);
            let mut on_chrome = vec![];
            if a.retry_on_chrome && !result.status.success() {
                // A test says beside its time that it opened a page on Blood Browser.
                let quick: BTreeSet<_> = timings(&timing)?
                    .into_iter()
                    .filter_map(|(name, _, quick)| quick.then_some(name))
                    .collect();
                on_chrome.extend(
                    (selected.iter().copied())
                        .filter(|name| quick.contains(*name) && !passed.contains(*name)),
                );
            }
            if !on_chrome.is_empty() {
                eprintln!("Again on Chrome: {}", on_chrome.join(", "));
                let mut again = rust_tests(&on_chrome);
                attach(&mut again, &mut browser, pool.as_ref())?;
                again.env("LARAVEL_TEST_BROWSER", "chrome");
                let ended = again.output()?;
                passed.extend(told(&ended));
                // The others that failed are not on Blood Browser, and stay as they are.
                if selected.iter().all(|name| passed.contains(*name)) {
                    result = ended;
                }
            }
            if let Some(pool) = pool.as_mut() {
                pool.check()?;
            }
            if let Some(pool) = pool {
                if a.reuse_pool && round + 1 < a.repeat && result.status.success() {
                    retained = Some(pool);
                } else {
                    pool.finish()?;
                }
            }
            if !a.reuse_browser || round + 1 == a.repeat || !result.status.success() {
                drop(browser.take());
            }
            let elapsed = t.elapsed().as_secs_f64();
            let mut durations = BTreeMap::<String, f64>::new();
            let mut on_blood = 0;
            for (name, seconds, quick) in timings(&timing)? {
                on_blood += usize::from(quick);
                durations.insert(name, seconds);
            }
            let mut ok = result.status.success();
            let count = if runner == "pest" {
                let manifest = format!("tests/{}.rs.json", cfg.suite);
                migration::extract(scratch.path())?;
                let check = Command::new("php")
                    .arg(scratch.path().join("junit.php"))
                    .arg(&manifest)
                    .arg(&junit)
                    .arg(a.pest.as_ref().unwrap())
                    .args(&selected)
                    .status()?;
                ok &= check.success();
                ok.then_some(selected.len())
            } else {
                ok &=
                    passed.len() == selected.len() && selected.iter().all(|n| passed.contains(*n));
                if ok {
                    for (name, elapsed) in &durations {
                        case_times.entry(name.clone()).or_default().push(*elapsed);
                    }
                }
                Some(passed.len())
            };
            success &= ok;
            if ok {
                times.entry(runner).or_default().push(elapsed);
            }
            eprintln!("{} {runner} {elapsed:.3}s ok={ok}", round + 1);
            if on_blood > 0 {
                eprintln!(
                    "{on_blood} tests on Blood Browser, {} of them again on Chrome. Chrome decides before a merge.",
                    on_chrome.len()
                );
            }
            records.push(
                json!({"round":round+1,"runner":runner,"browser_start_s":browser_start_s,"warm_browser":warm_browser,"pool_start_s":pool_start_s,"startup_s":startup_s,"parallel_start":need_browser && need_pool,"seconds":elapsed,"passed":count,"ok":ok,"passed_names":passed,"on_blood":on_blood,"again_on_chrome":on_chrome,"case_seconds":durations,"warm":warm_pool}),
            );
        }
    }
    let mut median = BTreeMap::new();
    for (runner, v) in &mut times {
        v.sort_by(f64::total_cmp);
        let m = (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.;
        median.insert(runner, m);
        eprintln!("{runner} median {m:.3}s");
    }
    let case_seconds: BTreeMap<_, _> = case_times
        .into_iter()
        .map(|(name, mut v)| {
            v.sort_by(f64::total_cmp);
            (name, (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.)
        })
        .collect();
    if let Some(path) = a.report {
        std::fs::write(
            path,
            serde_json::to_string_pretty(
                &json!({"outcome":if success {"passed"}else{"failed"},"selection_s":selection_s,"case_seconds":case_seconds,"shard":a.shard,"backend":backend,"server":a.server,"database":a.database,"redis":a.redis,"prewarm_browser":a.prewarm_browser,"reuse_browser":a.reuse_browser,"php_pool_size":pool_size,"workers":threads,"tia":tia,"candidates":selected,"build_s":build,"runs":records,"median_s":median,"success":success}),
            )?,
        )?;
    }
    ensure!(success, "failed or incomplete run");
    Ok(())
}

/// Show what the tests said, and give the names of those that passed.
fn told(result: &std::process::Output) -> BTreeSet<String> {
    let stdout = String::from_utf8_lossy(&result.stdout);
    print!("{stdout}");
    eprint!("{}", String::from_utf8_lossy(&result.stderr));
    stdout
        .lines()
        .filter_map(|line| line.strip_prefix("test ")?.strip_suffix(" ... ok"))
        .map(str::to_owned)
        .collect()
}

/// What each test left when it ended: its name, how many seconds it took and whether it was on Blood Browser.
fn timings(path: &Path) -> Result<Vec<(String, f64, bool)>> {
    std::fs::read_to_string(path)?
        .lines()
        .map(|line| {
            let row: Value = serde_json::from_str(line)?;
            let name = row[0].as_str().context("a timing without a name")?;
            let seconds = row[1].as_f64().context("a timing without seconds")?;
            Ok((name.to_owned(), seconds, row[2] == true))
        })
        .collect()
}

/// The tests of a suite, from what its binary lists.
struct Selection<'a> {
    /// The ones that aren't ignored, for any backend and filter: those a TIA plan has.
    listed: BTreeSet<&'a str>,
    /// The ones to run.
    selected: Vec<&'a str>,
    /// The ones that would run without their `#[ignore]`.
    ignored: Vec<&'a str>,
}

fn select<'a>(
    names: &'a str,
    ignored: &str,
    backend: &str,
    filter: Option<&str>,
) -> Result<Selection<'a>> {
    let left_out: BTreeSet<_> = ignored
        .lines()
        .filter_map(|line| line.strip_suffix(": test"))
        .collect();
    let mut selection = Selection {
        listed: BTreeSet::new(),
        selected: vec![],
        ignored: vec![],
    };
    for name in names.lines().filter_map(|line| line.strip_suffix(": test")) {
        let (scenario, side) = name
            .rsplit_once("::")
            .context("expected scenario::backend")?;
        ensure!(
            matches!(side, "php" | "rust"),
            "unknown test backend {side}"
        );
        let runs = !left_out.contains(name);
        if runs {
            selection.listed.insert(name);
        }
        if (backend == "both" || backend == side) && filter.is_none_or(|f| scenario.contains(f)) {
            if runs {
                selection.selected.push(name);
            } else {
                selection.ignored.push(name);
            }
        }
    }
    ensure!(
        !selection.selected.is_empty() || selection.ignored.is_empty(),
        "every matching test for {backend} is ignored"
    );
    ensure!(
        !selection.selected.is_empty(),
        "no matching test for {backend}"
    );
    Ok(selection)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NAMES: &str =
        "pays::php: test\npays::rust: test\nwaits::php: test\n\n3 tests, 0 benchmarks\n";

    #[test]
    fn ignored_tests_are_told_but_not_run() {
        let chosen = select(NAMES, "waits::php: test\n", "php", None).unwrap();
        assert_eq!(chosen.selected, ["pays::php"]);
        assert_eq!(chosen.ignored, ["waits::php"]);
        assert_eq!(chosen.listed, BTreeSet::from(["pays::php", "pays::rust"]));
        let chosen = select(NAMES, "", "both", Some("pays")).unwrap();
        assert_eq!(chosen.selected, ["pays::php", "pays::rust"]);
    }

    #[test]
    fn a_tia_plan_leaves_out_the_ignored_tests_too() {
        let chosen = select(NAMES, "waits::php: test\n", "php", None).unwrap();
        let plan = json!({"version": 1, "full_reason": null, "targets": {"app::suite": {
            "listed": ["pays::php", "pays::rust"], "selected": ["pays::php"], "all": false,
        }}});
        let affected = plan::validate(&plan, "suite", &chosen.listed).unwrap();
        assert_eq!(affected, BTreeSet::from(["pays::php".to_owned()]));
    }

    #[test]
    fn a_selection_without_tests_says_why() {
        let reason = |filter| {
            select(NAMES, "waits::php: test\n", "php", Some(filter))
                .err()
                .unwrap()
                .to_string()
        };
        assert_eq!(reason("waits"), "every matching test for php is ignored");
        assert_eq!(reason("sells"), "no matching test for php");
    }
}
