//! `rust_data = true`: `suite test` makes the rows of the factories in Rust.
//!
//! One process (migration/unit/data.rs) serves the PHP processes of a run. PHP lends it the connection of the
//! case, so the rows are in the transaction of the case.
use super::{Suite, browser};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};

pub(super) struct Data {
    process: Child,
    folder: tempfile::TempDir,
}

impl Data {
    pub(super) fn start(suite: &Suite) -> Result<Self> {
        let binary = browser::data(suite)?;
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
        let data = Self { process, folder };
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
        summary(&std::fs::read_to_string(self.log()).unwrap_or_default())
    }
}

fn summary(log: &str) -> String {
    let (mut rust, mut php) = (0, 0);
    let mut reasons: BTreeMap<String, usize> = BTreeMap::new();
    for line in log.lines() {
        let Ok((who, _, why)) = serde_json::from_str::<(String, String, String)>(line) else {
            continue;
        };
        if who == "rust" {
            rust += 1;
        } else {
            php += 1;
            let why = why.trim_start_matches("needs PHP (").trim_end_matches(')');
            *reasons
                .entry(why.lines().next().unwrap_or_default().to_owned())
                .or_default() += 1;
        }
    }
    let mut reasons: Vec<(String, usize)> = reasons.into_iter().collect();
    reasons.sort_by(|(a, one), (b, other)| other.cmp(one).then_with(|| a.cmp(b)));
    let mut text = format!("Factories: {rust} steps in Rust, {php} in PHP");
    for (why, count) in reasons.iter().take(10) {
        text.push_str(&format!("\n  {count} in PHP: {why}"));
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
        let log = "[\"rust\",\"A::factory()->create()\",\"\"]\n[\"php\",\"B::factory()->create()\",\"needs PHP (B runs PHP)\"]\nhalf a li";
        assert_eq!(
            super::summary(log),
            "Factories: 1 steps in Rust, 1 in PHP\n  1 in PHP: B runs PHP"
        );
    }
}
