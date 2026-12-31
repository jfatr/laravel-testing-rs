//! `rust_data = true`: `suite test` makes the rows of the factories in Rust.
//!
//! One process (migration/unit/data.rs) serves the PHP processes of a run. PHP lends it the connection of the
//! case, so the rows are in the transaction of the case.
use super::{Suite, browser};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub(super) struct Data {
    process: Child,
    _application_lock: std::fs::File,
    folder: tempfile::TempDir,
    /// Where the steps of the last run stay, one per line: who made the rows, the step and why PHP made them.
    kept: PathBuf,
}

impl Data {
    pub(super) fn start(suite: &Suite) -> Result<Self> {
        let (binary, application_lock) = browser::data(suite)?;
        // The path of a Unix socket has at most 103 bytes on macOS, and the temporary folder can be long.
        let folder = tempfile::Builder::new()
            .prefix("laravel-test-")
            .tempdir_in("/tmp")?;
        // What PHP is told, such as CACHE_STORE=array, has other names in laravel-rust.
        let kept = std::env::vars_os().filter(|(name, _)| {
            ["PATH", "HOME", "TMPDIR", "LARAVEL_TESTING_RS_DATA_DEBUG"]
                .iter()
                .any(|known| name == known)
        });
        let mut process = Command::new(&binary)
            .env_clear()
            .envs(kept)
            .arg(folder.path().join("data.sock"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .with_context(|| format!("Cannot start {}", binary.display()))?;
        let mut ready = String::new();
        let output = process.stdout.take().context("No output of the data")?;
        BufReader::new(output).read_line(&mut ready)?;
        let kept = suite.base.join(".laravel-test/data/steps.jsonl");
        let data = Self {
            process,
            _application_lock: application_lock,
            folder,
            kept,
        };
        ensure!(
            ready.trim() == "ready",
            "The process of the data in Rust did not start"
        );
        Ok(data)
    }

    fn log(&self) -> PathBuf {
        self.folder.path().join("steps.log")
    }

    pub(super) fn variables(&self) -> [(&'static str, PathBuf); 2] {
        [
            (
                "LARAVEL_TESTING_RS_DATA",
                self.folder.path().join("data.sock"),
            ),
            ("LARAVEL_TESTING_RS_DATA_LOG", self.log()),
        ]
    }

    /// Who made the rows, and why PHP made some.
    pub(super) fn report(&self) -> String {
        let steps = std::fs::read_to_string(self.log()).unwrap_or_default();
        let mut text = summary(&steps);
        if !steps.is_empty() && std::fs::write(&self.kept, &steps).is_ok() {
            text.push_str(&format!("\n  All of them: {}", self.kept.display()));
        }
        text
    }
}

/// `suite data [--config FILE] COMMAND [ARGUMENT]...`: runs a command, such as the browser tests of `migrate`,
/// whose cases have a PHP process each, with the process of the data.
pub(super) fn wrap(args: &[String]) -> Result<()> {
    let (config, command) = match args {
        [flag, config, command @ ..] if flag == "--config" => (config.as_str(), command),
        _ => ("laravel-testing.toml", args),
    };
    let [program, arguments @ ..] = command else {
        bail!("Usage: cargo laravel-test suite data [--config FILE] COMMAND [ARGUMENT]...");
    };
    let suite = Suite::load(&PathBuf::from(config))?;
    let data = Data::start(&suite)?;
    let status = Command::new(program)
        .args(arguments)
        .envs(data.variables())
        // The PHP of the suite reads this file itself, and the one of a case does it for this variable.
        .env(
            "LARAVEL_TESTING_RS_DATA_PHP",
            suite.asset("runner/rust-data.php"),
        )
        .env("LARAVEL_TESTING_RS_DATA_ROOT", &suite.root)
        .status()
        .with_context(|| format!("Cannot start {program}"))?;
    println!("{}", data.report());
    drop(data);
    if !status.success() {
        std::process::exit(status.code().unwrap_or(1));
    }
    Ok(())
}

fn summary(log: &str) -> String {
    let steps: Vec<(String, String, String, String)> = log
        .lines()
        .filter_map(|line| serde_json::from_str(line).ok())
        .collect();
    let count = |who: &str, kind: &str| {
        steps
            .iter()
            .filter(|step| step.0 == who && step.3 == kind)
            .count()
    };
    let mut text = format!(
        "Factories: {} in Rust, {} in PHP. Questions about the rows: {} in Rust, {} in PHP",
        count("rust", "rows"),
        count("php", "rows"),
        count("rust", "reads"),
        count("php", "reads")
    );
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for (_, _, why, _) in steps.iter().filter(|step| step.0 == "php") {
        let why = why.trim_start_matches("needs PHP (").trim_end_matches(')');
        *reasons
            .entry(why.lines().next().unwrap_or_default().to_owned())
            .or_default() += 1;
    }
    let mut reasons: Vec<(String, usize)> = reasons.into_iter().collect();
    reasons.sort_by(|(a, one), (b, other)| other.cmp(one).then_with(|| a.cmp(b)));
    for (why, count) in reasons.iter().take(10) {
        text.push_str(&format!("\n  {count} in PHP: {why}"));
    }
    for (_, step, why, _) in steps.iter().filter(|step| step.0 == "differs") {
        text.push_str(&format!("\n  Differs: {step}: {why}"));
    }
    text
}

impl Drop for Data {
    fn drop(&mut self) {
        // It ends with its input.
        drop(self.process.stdin.take());
        let _ = self.process.wait();
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_summary_says_why_php_made_the_rows() {
        let log = "[\"rust\",\"A::factory()->create()\",\"\",\"rows\"]\n[\"php\",\"B::factory()->create()\",\"needs PHP (B runs PHP)\",\"rows\"]\n[\"rust\",\"assertDatabaseHas\",\"\",\"reads\"]\n[\"differs\",\"A::count()\",\"PHP says 1 and Rust 2\",\"reads\"]\nhalf a li";
        assert_eq!(
            super::summary(log),
            "Factories: 1 in Rust, 1 in PHP. Questions about the rows: 1 in Rust, 0 in PHP\n  1 in PHP: B runs PHP\n  Differs: A::count(): PHP says 1 and Rust 2"
        );
    }
}
