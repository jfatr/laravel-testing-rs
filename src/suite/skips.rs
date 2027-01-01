//! What the cases of a run of `suite rust` did. The evaluator writes it in a file, and the totals come only from there:
//! libtest counts a skipped case as passed, and its lines break when a case writes to the output or ends the program.
use crate::process::Start;
use anyhow::{Context, Result};
use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufReader, IsTerminal, Write};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// What the cases of a run did.
#[derive(Default)]
pub(super) struct Ran {
    /// Whether cargo ended well.
    pub(super) success: bool,
    /// The cases that libtest said it would run.
    started: usize,
    passed: usize,
    /// Those that failed because they need PHP, because they lack a class that the project has to register, and for
    /// another reason.
    php: usize,
    class: usize,
    own: usize,
    /// Each skipped case with its reason.
    skipped: BTreeMap<String, String>,
}

impl Ran {
    /// The total, in the words of `suite test`, and the skipped cases. `names`: the file and the title of each case.
    pub(super) fn summary(
        &self,
        cases: usize,
        ran: Duration,
        names: &BTreeMap<&str, (&str, &str)>,
    ) -> String {
        let failed = self.php + self.class + self.own;
        let mut text = format!(
            "Rust backend: {} passed, {} skipped, {failed} failed of {cases} cases in {:.1} s\n",
            self.passed,
            self.skipped.len(),
            ran.as_secs_f64()
        );
        let lost = self
            .started
            .saturating_sub(self.passed + self.skipped.len() + failed);
        if lost > 0 {
            text.push_str(&format!("Did not finish: {lost}\n"));
        }
        if self.skipped.is_empty() {
            return text;
        }
        text.push_str(&format!(
            "Tests that were skipped: {}\n",
            self.skipped.len()
        ));
        let mut lines: Vec<String> = self
            .skipped
            .iter()
            .map(|(case, reason)| {
                let name = names
                    .get(case.as_str())
                    .map_or_else(|| case.clone(), |(file, title)| format!("{file}: {title}"));
                let said = if reason.is_empty() { "" } else { ": " };
                format!("- {name}{said}{reason}\n")
            })
            .collect();
        lines.sort();
        text.extend(lines);
        text
    }

    /// Why the cases failed: those that need PHP, and apart those that lack only a class. Both totals are said, as which
    /// of them counts is the project's to decide.
    pub(super) fn failures(&self) -> String {
        let (php, class, own) = (self.php, self.class, self.own);
        if php + class + own == 0 {
            return String::new();
        }
        format!(
            "Of {} that failed, {php} need PHP, {class} lack a class of the application in Rust and {own} fail for another reason.\nNeed PHP: {php}, or {} with those that lack a class.\n",
            php + class + own,
            php + class
        )
    }

    /// Reads a line that the evaluator wrote when a case ended: `pass`, why it failed, or `skip` with its name and the
    /// reason between tabs.
    fn record(&mut self, line: &str) {
        match line.trim_end_matches('\n') {
            "pass" => self.passed += 1,
            "php" => self.php += 1,
            "class" => self.class += 1,
            "own" => self.own += 1,
            line => {
                if let Some((case, reason)) = line
                    .strip_prefix("skip\t")
                    .and_then(|rest| rest.split_once('\t'))
                {
                    self.skipped
                        .insert(case.to_string(), reason.trim_end().to_string());
                }
            }
        }
    }

    /// The lines that the evaluator added since the last time.
    fn read(&mut self, records: &mut impl BufRead) -> Result<()> {
        let mut row = String::new();
        while records.read_line(&mut row)? > 0 {
            self.record(&row);
            row.clear();
        }
        Ok(())
    }

    /// A line of libtest as people have to read it.
    fn line(&mut self, line: &str) -> String {
        let plain = plain(line);
        let plain = plain.trim_end();
        if let Some((case, end)) = plain
            .strip_prefix("test ")
            .and_then(|rest| rest.rsplit_once(" ... "))
        {
            if end == "ok" && self.skipped.contains_key(case) {
                return format!("test {case} ... skipped\n");
            }
        } else if let Some(count) = plain
            .strip_prefix("running ")
            .and_then(|rest| rest.split(' ').next())
            .and_then(|count| count.parse().ok())
        {
            self.started = count;
        } else if plain.starts_with("test result: ") && !self.skipped.is_empty() {
            let count = plain
                .split_once(" passed;")
                .and_then(|(before, _)| before.rsplit(' ').next());
            if let Some(passed) = count.and_then(|count| count.parse::<usize>().ok()) {
                let skipped = self.skipped.len();
                return line.replacen(
                    &format!("{passed} passed;"),
                    &format!(
                        "{} passed; {skipped} skipped;",
                        passed.saturating_sub(skipped)
                    ),
                    1,
                );
            }
        }
        line.to_string()
    }
}

/// Without the colors. A terminal may also end them with `ESC(B` or with `^O`.
fn plain(line: &str) -> String {
    let line = line.replace("\u{1b}(B", "").replace('\u{f}', "");
    let mut parts = line.split("\u{1b}[");
    let mut text = parts.next().unwrap_or_default().to_string();
    for part in parts {
        text.push_str(part.split_once('m').map_or(part, |(_, rest)| rest));
    }
    text
}

/// Runs the cases, with their output as it comes. `records`: the file that the evaluator writes to.
pub(super) fn run(mut command: Command, records: &Path) -> Result<Ran> {
    let mut records = BufReader::new(File::open(records)?);
    // It sees a pipe, and would leave its colors out.
    if std::io::stdout().is_terminal() {
        command.arg("--color=always");
    }
    let mut child = command
        .stdout(Stdio::piped())
        .launch()
        .context("Cannot start cargo")?;
    let mut output = BufReader::new(child.stdout.take().context("The output of cargo")?);
    let (sender, lines) = mpsc::channel();
    std::thread::spawn(move || {
        loop {
            let mut line = Vec::new();
            match output.read_until(b'\n', &mut line) {
                Ok(1..) if sender.send(line).is_ok() => {}
                _ => return,
            }
        }
    });
    let mut ran = Ran::default();
    let mut ended: Option<(bool, Instant)> = None;
    loop {
        match lines.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                // A case writes its record before libtest says that it ended.
                ran.read(&mut records)?;
                let line = match std::str::from_utf8(&line) {
                    Ok(text) => ran.line(text).into_bytes(),
                    Err(_) => line,
                };
                let mut stdout = std::io::stdout().lock();
                stdout.write_all(&line)?;
                stdout.flush()?;
            }
            Err(RecvTimeoutError::Disconnected) => break,
            // A program that a case left running can hold the output: no more of it is awaited then.
            Err(RecvTimeoutError::Timeout) => match ended {
                Some((_, at)) if at.elapsed() > Duration::from_millis(500) => break,
                Some(_) => {}
                None => {
                    ended = child
                        .try_wait()?
                        .map(|status| (status.success(), Instant::now()))
                }
            },
        }
    }
    ran.read(&mut records)?;
    ran.success = match ended {
        Some((success, _)) => success,
        None => child.wait()?.success(),
    };
    Ok(ran)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_skipped_case_is_none_of_those_that_passed() {
        let mut ran = Ran::default();
        let mut records =
            "pass\nskip\tFooTest__it_waits\tno network\nskip\tFooTest__it_rests\t\nphp\n"
                .as_bytes();
        ran.read(&mut records).unwrap();
        let lines = [
            "test FooTest__it_works ... ok\n",
            "test FooTest__it_waits ... \u{1b}[32mok\u{1b}(B\u{1b}[m\n",
            "test FooTest__it_rests ... \u{1b}[32mok\u{1b}[m\u{f}\n",
            "test FooTest__it_fails ... FAILED\n",
            "test result: FAILED. 3 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n",
        ];
        let shown: String = lines.iter().map(|line| ran.line(line)).collect();
        assert_eq!(
            shown,
            "test FooTest__it_works ... ok\ntest FooTest__it_waits ... skipped\ntest FooTest__it_rests ... skipped\ntest FooTest__it_fails ... FAILED\ntest result: FAILED. 1 passed; 2 skipped; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
        );
        let names = BTreeMap::from([("FooTest__it_waits", ("tests/FooTest.php", "it waits"))]);
        assert_eq!(
            ran.summary(4, Duration::from_millis(1234), &names),
            "Rust backend: 1 passed, 2 skipped, 1 failed of 4 cases in 1.2 s\nTests that were skipped: 2\n- FooTest__it_rests\n- tests/FooTest.php: it waits: no network\n"
        );
    }

    #[test]
    fn the_totals_come_from_what_each_case_wrote() {
        let mut ran = Ran::default();
        // The first case wrote to the output, and the last one ended the program.
        for line in [
            "running 7 tests\n",
            "test a ... something\n",
            "ok\n",
            "test g ... ",
        ] {
            assert_eq!(ran.line(line), line);
        }
        let mut records = "pass\nphp\nclass\nown\nphp\npass\n".as_bytes();
        ran.read(&mut records).unwrap();
        assert_eq!(
            ran.summary(7, Duration::from_secs(1), &BTreeMap::new()),
            "Rust backend: 2 passed, 0 skipped, 4 failed of 7 cases in 1.0 s\nDid not finish: 1\n"
        );
        assert_eq!(
            ran.failures(),
            "Of 4 that failed, 2 need PHP, 1 lack a class of the application in Rust and 1 fail for another reason.\nNeed PHP: 2, or 3 with those that lack a class.\n"
        );
        assert_eq!(Ran::default().failures(), "");
    }
}
