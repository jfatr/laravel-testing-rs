pub mod cargo;
pub mod explain;
pub mod git;
pub mod js;
pub mod libtest;
pub mod llvm;
pub mod map;
pub mod record;
pub mod run;
pub mod select;

pub use git::{ChangeKind, FileChange};
pub use map::{Binary, FORMAT, Function, Map, Span, Test};
pub use select::affected;

use std::path::PathBuf;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand, ValueEnum};

/// Test impact analysis: record which code each test runs, then run only the tests a change affects.
#[derive(Parser)]
#[command(
    name = "cargo laravel-test tia",
    about = "Test impact analysis for Laravel for Rust suites"
)]
struct Tia {
    #[command(subcommand)]
    command: Command,
    #[arg(long, global = true, env = "LARAVEL_TIA_MAP_DIR")]
    map_dir: Option<PathBuf>,
    #[arg(long, global = true)]
    manifest_dir: Option<PathBuf>,
}

#[derive(Subcommand)]
enum Command {
    #[command(
        about = "Build the suite with coverage, run every test alone and write the map for HEAD"
    )]
    Record {
        #[arg(long)]
        output: Option<PathBuf>,
        #[arg(long, short)]
        jobs: Option<usize>,
        #[arg(long)]
        include_ignored: bool,
        #[arg(long)]
        allow_dirty: bool,
        #[arg(long, default_value_t = 300)]
        timeout_secs: u64,
        #[arg(long)]
        target_dir: Option<PathBuf>,
        #[arg(last = true)]
        cargo_args: Vec<String>,
    },
    #[command(
        about = "Run only the tests affected by the changes since the newest recorded ancestor"
    )]
    Run {
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        map: Option<PathBuf>,
        #[arg(long, value_enum)]
        runner: Option<RunnerArg>,
        #[arg(long, value_enum, default_value_t = GranularityArg::Function)]
        granularity: GranularityArg,
        #[arg(long)]
        dry_run: bool,
        /// Write a versioned test plan to stdout without launching a test runner.
        #[arg(long, conflicts_with_all = ["dry_run", "no_list"])]
        plan_json: bool,
        /// Skip listing the current tests: faster, but tests and binaries added since the map are not detected.
        #[arg(long)]
        no_list: bool,
        #[arg(long = "cargo-arg", allow_hyphen_values = true)]
        cargo_args: Vec<String>,
        #[arg(last = true)]
        runner_args: Vec<String>,
    },
    #[command(
        about = "Explain why a file or line selects tests, or what a test covered and whether it runs now"
    )]
    Explain {
        target: String,
        #[arg(long)]
        base: Option<String>,
        #[arg(long)]
        map: Option<PathBuf>,
        #[arg(long, value_enum, default_value_t = GranularityArg::Function)]
        granularity: GranularityArg,
    },
}

#[derive(Clone, Copy, ValueEnum)]
enum RunnerArg {
    Nextest,
    Cargo,
}

#[derive(Clone, Copy, ValueEnum)]
enum GranularityArg {
    Function,
    File,
}

impl From<GranularityArg> for select::Granularity {
    fn from(value: GranularityArg) -> Self {
        match value {
            GranularityArg::Function => select::Granularity::Function,
            GranularityArg::File => select::Granularity::File,
        }
    }
}

/// Runs as rustc when `record` builds the suite with coverage: returns the exit code to end with.
pub fn rustc_wrapper(args: &[String]) -> Option<i32> {
    if std::env::var_os(cargo::WRAPPER_ENV).is_none()
        || args.is_empty()
        || matches!(args[0].as_str(), "tia" | "laravel-test" | "suite")
    {
        return None;
    }
    Some(cargo::wrap_rustc(args).unwrap_or_else(|error| {
        eprintln!("laravel-test tia wrapper: {error:#}");
        1
    }))
}

/// Runs `cargo laravel-test tia ARGS`: returns the exit code to end with.
pub fn main(args: &[String]) -> i32 {
    match run_cli(args) {
        Ok(code) => code,
        Err(error) => {
            eprintln!("laravel-test tia: {error:#}");
            2
        }
    }
}

fn run_cli(args: &[String]) -> Result<i32> {
    let tia = Tia::parse_from(std::iter::once("tia".to_string()).chain(args.iter().cloned()));
    let dir = match &tia.manifest_dir {
        Some(dir) => dir.clone(),
        None => std::env::current_dir()?,
    };
    let build_args: &[String] = match &tia.command {
        Command::Record { cargo_args, .. } => cargo_args,
        _ => &[],
    };
    let workspace = cargo::workspace(&dir, build_args)?;
    let map_dir = tia
        .map_dir
        .clone()
        .unwrap_or_else(|| workspace.target_dir.join("laravel-tia").join("maps"));
    match tia.command {
        Command::Record {
            output,
            jobs,
            include_ignored,
            allow_dirty,
            timeout_secs,
            target_dir,
            cargo_args,
        } => {
            let jobs = jobs.unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(|n| (n.get() / 2).max(1))
                    .unwrap_or(4)
            });
            record::record(
                &workspace,
                &record::Options {
                    cargo_args,
                    output,
                    map_dir,
                    jobs,
                    include_ignored,
                    allow_dirty,
                    timeout: Duration::from_secs(timeout_secs),
                    target_dir,
                },
            )?;
            Ok(0)
        }
        Command::Run {
            base,
            map,
            runner,
            granularity,
            dry_run,
            plan_json,
            no_list,
            cargo_args,
            runner_args,
        } => run::run(
            &workspace,
            &run::Options {
                base,
                map,
                map_dir,
                cargo_args,
                runner_args,
                runner: runner.map(|r| match r {
                    RunnerArg::Nextest => run::Runner::Nextest,
                    RunnerArg::Cargo => run::Runner::Cargo,
                }),
                granularity: granularity.into(),
                dry_run,
                plan_json,
                list: !no_list,
            },
        ),
        Command::Explain {
            target,
            base,
            map,
            granularity,
        } => {
            let repo = git::toplevel(&workspace.root)?;
            let (map, _) = run::locate_map(&repo, base.as_deref(), map.as_deref(), &map_dir)?
                .context("no map recorded for this commit or its ancestors")?;
            explain::explain(&workspace, &map, &target, granularity.into())?;
            Ok(0)
        }
    }
}
