//! The browser that the direct engine drives, which `LARAVEL_TEST_BROWSER` chooses when the tests run: Chrome,
//! or Blood Browser for a quick pass.
use std::cell::Cell;
use std::io::Write as _;
use std::sync::Once;

use tokio::sync::Mutex;

use super::engine::{Browser, Error, LaunchOptions};

const CHOICE: &str = "LARAVEL_TEST_BROWSER";
/// Where Blood Browser is. Nothing looks for it or downloads it.
const EXECUTABLE: &str = "LARAVEL_BROWSER_BLOOD";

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
    note(is_quick);
    let mut started = STARTED.lock().await;
    if let Some(browser) = started.as_ref().filter(|browser| browser.is_running()) {
        return Ok(browser.clone());
    }
    let browser = if is_quick {
        launch().await?
    } else {
        let browser = Browser::shared()?;
        check(&browser, false).await?;
        browser
    };
    Ok(started.insert(browser).clone())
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
        Browser::launch_blood(&options).await?
    } else {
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
        let _ = writeln!(
            std::io::stderr(),
            "The tests of the direct engine run on {version}{note}."
        );
    });
    Ok(())
}
