//! The browser that the direct engine drives, which `LARAVEL_TEST_BROWSER` chooses when the tests run: Chrome,
//! or Blood Browser for a quick pass.
use std::cell::Cell;
use std::future::poll_fn;
use std::io::Write as _;
use std::pin::pin;
use std::sync::Once;

use tokio::sync::Mutex;

use super::engine::{Browser, Error, LaunchOptions};
use crate::starting;

const CHOICE: &str = "LARAVEL_TEST_BROWSER";
/// Where Blood Browser is. Nothing looks for it or downloads it.
const EXECUTABLE: &str = "LARAVEL_BROWSER_BLOOD";

/// How the line begins that says which browser it was.
const TELLS: &str = "The tests of the direct engine run on ";

thread_local! {
    /// Whether the test of this thread opened a page on Blood Browser. A test has a runtime of one thread.
    static WAS_QUICK: Cell<bool> = const { Cell::new(false) };
}

/// Whether the tests ask for the quick pass on Blood Browser.
///
/// # Errors
/// Returns what to set when the choice is unknown.
#[doc(hidden)]
pub fn is_quick() -> std::result::Result<bool, String> {
    let choice = std::env::var_os(CHOICE).unwrap_or_default();
    match choice.to_str() {
        Some("" | "chrome") => Ok(false),
        Some("blood") => Ok(true),
        _ => Err(format!("{CHOICE} is chrome or blood, not {choice:?}")),
    }
}

/// What the output of a run says of its browser, for who keeps that output to itself.
#[doc(hidden)]
pub fn told(output: &str) -> Option<&str> {
    let line = output.lines().find(|line| line.contains(TELLS))?;
    line.find(TELLS).map(|at| &line[at..])
}

/// Whether the test of this thread was on Blood Browser, since the last time that this was asked.
pub(crate) fn was_quick() -> bool {
    WAS_QUICK.take()
}

/// Say that the test of this thread opens its pages on the chosen browser, or that it no longer does.
pub(super) fn note(is_quick: bool) {
    WAS_QUICK.set(is_quick);
}

/// The process's browser, started on first use and again if it stopped.
pub(super) async fn browser() -> std::result::Result<Browser, Error> {
    static STARTED: Mutex<Option<Browser>> = Mutex::const_new(None);
    let is_quick = is_quick().map_err(Error::Chrome)?;
    let mut started = STARTED.lock().await;
    let browser = if let Some(browser) = started.as_ref().filter(|browser| browser.is_running()) {
        browser.clone()
    } else {
        let browser = if is_quick {
            launch().await?
        } else {
            let browser = {
                let _alone = starting();
                Browser::shared()?
            };
            check(&browser, false).await?;
            browser
        };
        started.insert(browser).clone()
    };
    note(is_quick);
    Ok(browser)
}

/// Start a browser of its own.
pub(super) async fn launch() -> std::result::Result<Browser, Error> {
    let is_quick = is_quick().map_err(Error::Chrome)?;
    let mut options = LaunchOptions::default();
    let browser = if is_quick {
        let path = std::env::var_os(EXECUTABLE).filter(|path| !path.is_empty());
        let path = path.ok_or_else(|| {
            Error::Chrome(format!(
                "{CHOICE}=blood needs the path of Blood Browser in {EXECUTABLE}"
            ))
        })?;
        options.executable = Some(path.into());
        let mut launched = pin!(Browser::launch_blood(&options));
        let mut is_first = true;
        // Its process starts the first time that this is asked, and then it says what it is.
        poll_fn(|context| {
            let _alone = std::mem::take(&mut is_first).then(starting);
            launched.as_mut().poll(context)
        })
        .await?
    } else {
        let _alone = starting();
        Browser::launch(&options)?
    };
    check(&browser, is_quick).await?;
    Ok(browser)
}

/// Check that it is the chosen one, and tell which it is, once.
async fn check(browser: &Browser, is_quick: bool) -> std::result::Result<(), Error> {
    static TOLD: Once = Once::new();
    let version = browser.version().await?;
    if !is_quick && version.starts_with("blood-browser") {
        return Err(Error::Chrome(format!(
            "LARAVEL_BROWSER_CHROME names {version}: ask for it with {CHOICE}=blood"
        )));
    }
    let note = if is_quick {
        ", not on Chrome. It is a quick pass: run them on Chrome before a merge"
    } else {
        ""
    };
    // Not with a macro, whose words libtest hides when the tests pass.
    TOLD.call_once(|| {
        let _ = writeln!(std::io::stderr(), "{TELLS}{version}{note}.");
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::told;

    #[test]
    fn the_browser_is_found_in_the_middle_of_a_line() {
        let output = "running 1 test\ntest a::php ... The tests of the direct engine run on blood-browser 0.1.12, not on Chrome.\nok\n";
        let line = "The tests of the direct engine run on blood-browser 0.1.12, not on Chrome.";
        assert_eq!(told(output), Some(line));
        assert_eq!(told("running 1 test\nok\n"), None);
    }
}
