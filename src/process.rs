//! Starting programs, one at a time.
//!
//! macOS has no call that makes a pipe which other programs don't inherit: the standard library makes it and then
//! marks it. A program that another thread starts in between gets its writing end and keeps it while it lives, so
//! whoever reads the pipe waits for that program too. PHP starts while rustc compiles, and waits for what rustc
//! makes: each would wait for the other. So nothing here starts while a pipe is being made.
use std::io::Result;
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::sync::{Mutex, PoisonError};

static STARTING: Mutex<()> = Mutex::new(());

/// What `spawn()`, `status()` and `output()` of a command do, without that fault.
pub(crate) trait Start {
    fn launch(&mut self) -> Result<Child>;
    fn finish(&mut self) -> Result<ExitStatus>;
    /// What it writes, its errors too.
    fn answer(&mut self) -> Result<Output>;
    /// What it writes, with its errors somewhere else.
    fn answer_with(&mut self, errors: Stdio) -> Result<Output>;
}

impl Start for Command {
    fn launch(&mut self) -> Result<Child> {
        // It keeps nothing: what a panic leaves is as good.
        let _turn = STARTING.lock().unwrap_or_else(PoisonError::into_inner);
        self.spawn()
    }

    fn finish(&mut self) -> Result<ExitStatus> {
        self.launch()?.wait()
    }

    fn answer(&mut self) -> Result<Output> {
        self.answer_with(Stdio::piped())
    }

    fn answer_with(&mut self, errors: Stdio) -> Result<Output> {
        self.stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(errors)
            .launch()?
            .wait_with_output()
    }
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn does_not_wait_for_a_program_that_another_thread_starts() {
        let began = Instant::now();
        std::thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while began.elapsed() < Duration::from_secs(3) {
                        let mut other = Command::new("sleep").arg("30").launch().unwrap();
                        std::thread::sleep(Duration::from_millis(2));
                        // It is stopped late, so that who waits for it is seen.
                        std::thread::spawn(move || {
                            std::thread::sleep(Duration::from_secs(1));
                            let _ = other.kill();
                            let _ = other.wait();
                        });
                    }
                });
            }
            while began.elapsed() < Duration::from_secs(3) {
                let asked = Instant::now();
                assert!(Command::new("true").answer().unwrap().status.success());
                assert!(asked.elapsed() < Duration::from_millis(900));
            }
        });
    }
}
