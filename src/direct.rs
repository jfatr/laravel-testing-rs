//! The direct Chrome engine behind the names that a translated browser test uses.
//!
//! With `LARAVEL_TEST_BROWSER_ENGINE=direct`, the translator writes the tests whose every operation is
//! here against this module instead of `laravel_browser`, and leaves the others on Playwright. What is
//! missing here doesn't compile: nothing falls back while a test runs.
//!
//! The waits are those of `browser.rs` and `browser_probe.rs`, over an engine that answers each read
//! from one document, so a navigation can't leave half a read.
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use crate::wait_limit;

use ::laravel_browser::direct as engine;
use ::laravel_browser::playwright_rs::protocol as pw;
use ::laravel_browser::{Browse, CaseProxy};
use serde::{Serialize, de::DeserializeOwned};
use tokio::sync::OnceCell;
use tokio::time::{Instant, sleep, timeout, timeout_at};

mod grammar;
pub mod pages;
mod session;
mod url;

pub use session::{APIRequestContext, APIResponse, BrowserContext, Session, WebStorage};

// A role adapter names the crate from the root of the tests too.
#[doc(hidden)]
pub use crate::direct as laravel_browser;

/// The paths of the Playwright client in translated code.
pub mod playwright_rs {
    pub use super::{Error, Result, expect};
    pub use protocol::{
        APIRequestContext, APIResponse, AriaRole, BrowserContext, ClickOptions, Cookie,
        FetchOptions, GetByRoleOptions, GotoOptions, LocalStorageItem, Locator, Origin, Page,
        PressSequentiallyOptions, StorageState, WaitForOptions, WaitForState, WaitUntil,
        WebStorage,
    };
    /// Its handles and options.
    pub mod protocol {
        pub use crate::direct::{
            APIRequestContext, APIResponse, Animations, BrowserContext, Caret, ClickOptions,
            Desktop as CDPSession, GotoOptions, KeyboardModifier, Locator, MouseButton,
            PressSequentiallyOptions, Scale, ScreenshotOptions, Tab as Page,
            WaitForFunctionOptions, WaitUntil, WebStorage,
        };
        // They hold data only, so a value of one engine is one of the other.
        pub use ::laravel_browser::playwright_rs::protocol::{
            AriaRole, ClearCookiesOptions, Cookie, FetchOptions, GetByRoleOptions,
            LocalStorageItem, Origin, StorageState, WaitForOptions, WaitForState,
        };
    }
}

const INTERVAL: Duration = Duration::from_millis(10);
/// A year, in milliseconds.
const FOREVER: f64 = 31_536_000_000.0;
/// How many waits for a function there were.
static WAITS: AtomicU64 = AtomicU64::new(0);

/// Why a step failed, with the kinds that translated waits tell apart.
#[derive(Debug, Clone)]
pub enum Error {
    /// An action or a read ran out of time.
    Timeout(String),
    /// An assertion ran out of time.
    AssertionTimeout(String),
    /// Any other failure, as the engine tells it.
    Other(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Timeout(message) => write!(f, "Timeout: {message}"),
            Self::AssertionTimeout(message) => write!(f, "Assertion timeout: {message}"),
            Self::Other(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Error {}

impl From<engine::Error> for Error {
    fn from(error: engine::Error) -> Self {
        match error {
            engine::Error::Timeout(message) => Self::Timeout(message),
            engine::Error::Assertion(message) => Self::AssertionTimeout(message),
            // The test could take it for an element that isn't there, and pass when it has to fail.
            engine::Error::Selector(message) if message.starts_with("unsupported ") => panic!(
                "the direct engine doesn't read this selector, so translate without \
                 LARAVEL_TEST_BROWSER_ENGINE: {message}"
            ),
            error => Self::Other(error.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;

/// Whether the document that ran a script went away before it answered.
fn is_replaced(error: &Error) -> bool {
    matches!(error, Error::Other(message) if message.contains("context was destroyed"))
}

/// What to do with a test that builds a selector that this engine doesn't take.
const INSTEAD: &str = "put the comment `// browser-engine: playwright` in this test and translate it again: Playwright will \
     run it, and the other tests stay as they are";

fn has_form(selector: &str, forms: &[&str]) -> bool {
    forms.iter().any(|form| {
        let form = ::laravel_browser::Regex::new(form).expect("the translator wrote it");
        form.is_match(selector)
    })
}

/// A selector that a test built, once it has one of the forms that the translator found for it. A value that it
/// put outside of quotes can only be a name or a number there, which both engines read alike.
///
/// # Panics
/// Panics when it holds anything else.
#[doc(hidden)]
pub fn checked<S: AsRef<str>>(selector: S, forms: &[&str]) -> S {
    assert!(
        has_form(selector.as_ref(), forms),
        "the direct engine didn't run this step: the selector {:?} has a value outside of quotes that isn't a name or \
         a number. Quote it, or {INSTEAD}",
        selector.as_ref()
    );
    selector
}

/// A selector that only the test knows, once it has one of these forms or is written with what both engines are
/// known to read alike, as `migration/browser-selectors.grammar` says. Where the step takes the name of a field or
/// of a button too, `is_selector` tells them apart: a name is the same on both.
///
/// # Panics
/// Panics when it is anything else, whatever Playwright would do with it.
#[doc(hidden)]
pub fn read<S: AsRef<str>>(
    selector: S,
    forms: &[&str],
    is_selector: Option<fn(&str) -> bool>,
) -> S {
    let written = selector.as_ref();
    if is_selector.is_some_and(|is_selector| !is_selector(written)) || has_form(written, forms) {
        return selector;
    }
    if let Err(rest) = grammar::reads(written) {
        let place = if rest.is_empty() {
            "at its end".to_owned()
        } else {
            format!("from {rest:?} on")
        };
        panic!(
            "the direct engine didn't run this step: the test built the selector {written:?}, and {place} it isn't one \
             that this engine is known to read as Playwright does. If the application wrote it, look there first. \
             Otherwise {INSTEAD}"
        );
    }
    selector
}

/// Whether these bytes are the ones that the translator read. It gives the same number to them.
#[doc(hidden)]
pub const fn is_source(bytes: &[u8], sum: u64) -> bool {
    let mut read = 0;
    let mut at = 0;
    while at < bytes.len() {
        read = (read * 257 + bytes[at] as u64) % 9_007_199_254_740_881;
        at += 1;
    }
    read == sum
}

/// The engine works from any runtime, so a step runs where the test does.
pub async fn run<F: Future>(future: F) -> F::Output {
    future.await
}

/// A test's application, with a browser of the direct engine.
pub struct TestApp {
    app: crate::TestApp,
    browser: OnceCell<(Arc<Session>, Option<CaseProxy>)>,
}

impl std::ops::Deref for TestApp {
    type Target = crate::TestApp;
    fn deref(&self) -> &crate::TestApp {
        &self.app
    }
}

impl Drop for TestApp {
    /// Its tab goes with it, whoever still has the page, such as a static of the role adapter.
    fn drop(&mut self) {
        if let Some((session, _)) = self.browser.get() {
            session.close();
        }
    }
}

impl TestApp {
    #[doc(hidden)]
    pub fn new(app: crate::TestApp) -> Self {
        Self {
            app,
            browser: OnceCell::new(),
        }
    }

    /// Open the test's context on its first visit. The engine has one tab for each context, so the
    /// translator leaves a test that visits twice to Playwright, which opens another tab.
    async fn open(&self, base: &str) -> Page {
        assert!(
            !self.browser.initialized(),
            "the direct engine has one tab for each test"
        );
        let (context, _) = self
            .browser
            .get_or_init(|| async {
                let base = Browse::normalize_url(base);
                let proxy = match &self.app.case_id {
                    Some(id) => Some(CaseProxy::start(&base, id).await),
                    None => None,
                };
                let mut options = engine::ContextOptions::default();
                options.proxy = proxy.as_ref().map(|proxy| proxy.url().to_owned());
                // A page is idle once its frames are, too.
                options.follows_network = true;
                let through = options.proxy.clone();
                let context = async {
                    let browser = {
                        let _alone = crate::starting();
                        engine::Browser::shared()?
                    };
                    browser.context_with(&base, options).await
                };
                let context = context
                    .await
                    .unwrap_or_else(|error| panic!("couldn't open a browser context: {error}"));
                (Arc::new(Session::new(context, through)), proxy)
            })
            .await;
        Page(Tab(Arc::clone(context)))
    }

    /// As [`crate::TestApp::visit`].
    pub async fn visit(&self, path: &str) -> Page {
        let page = self.open(self.app.url()).await;
        page.visit(path).await;
        page
    }

    /// As [`crate::TestApp::visit_at`]. The engine's one tab has its own context.
    pub async fn visit_at(&self, target: &str) -> Page {
        let page = self.open(self.app.url()).await;
        let url = self.app.address(target);
        let result = page.0.page().goto(&url).await;
        page.check("visit", &url, result);
        page
    }

    /// As [`crate::TestApp::visit_frontend`].
    pub async fn visit_frontend(&self, path: &str) -> Page {
        let base = self.app.frontend_origin(path);
        let page = self.open(&base).await;
        page.visit(path).await;
        page
    }

    /// As [`crate::TestApp::browser_fakes`].
    pub fn browser_fakes(&self, mail: bool, http: bool, disks: &[&str]) {
        self.browser_fake_plan(mail, http, disks, &[], false);
    }

    /// As [`crate::TestApp::browser_fake_plan`].
    pub fn browser_fake_plan(
        &self,
        mail: bool,
        http: bool,
        disks: &[&str],
        jobs: &[&str],
        queue: bool,
    ) {
        assert!(!self.browser.initialized(), "late browser fakes");
        self.app.browser_fake_plan(mail, http, disks, jobs, queue);
    }

    /// As [`crate::TestApp::pest_desktop`].
    ///
    /// # Errors
    /// Returns the engine's error when Chrome refuses a setting.
    pub async fn pest_desktop(&self, page: &Page) -> Result<Desktop> {
        let tab = page.0.page();
        tab.add_init_script(crate::frontend::SIGNALS).await?;
        let first = crate::frontend::FIRST.replace("SIGNALS", crate::frontend::SIGNALS);
        let _ = page.0.evaluate::<(), serde_json::Value>(&first, None).await;
        tab.set_timezone("UTC").await?;
        let desktop = Desktop(page.0.clone());
        self.pest_resize(page, &desktop, 1728, 1117).await?;
        Ok(desktop)
    }

    /// As [`crate::TestApp::pest_resize`].
    ///
    /// # Errors
    /// Returns the engine's error when Chrome refuses the size.
    pub async fn pest_resize(
        &self,
        page: &Page,
        _desktop: &Desktop,
        width: u32,
        height: u32,
    ) -> Result<()> {
        Ok(page.0.page().resize(width, height, 2.0).await?)
    }

    /// As [`crate::TestApp::assert_visibility`].
    pub async fn assert_visibility(&self, page: &Page, selector: &str, visible: bool) {
        let locator = page.0.locator(selector);
        Self::expect_visibility(&locator, visible)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "expected visible={visible} for {selector} at {}: {error:?}",
                    page.url()
                )
            });
    }

    /// As [`crate::TestApp::assert_enabled`].
    pub async fn assert_enabled(&self, page: &Page, selector: &str, enabled: bool) {
        Self::expect_enabled(&page.0.locator(selector), enabled)
            .await
            .unwrap_or_else(|error| {
                panic!(
                    "expected enabled={enabled} for {selector} at {}: {error:?}",
                    page.url()
                )
            });
    }

    /// As [`crate::TestApp::first_visible`].
    pub async fn first_visible(&self, page: &Page, selector: &str) -> bool {
        Self::locator_visible(&page.0.locator(selector).first())
            .await
            .unwrap_or_else(|error| panic!("checking visibility of {selector}: {error:?}"))
    }

    /// As [`crate::TestApp::first_enabled`].
    pub async fn first_enabled(&self, page: &Page, selector: &str) -> bool {
        let first = page.0.locator(selector).first();
        first
            .is_enabled()
            .await
            .unwrap_or_else(|error| panic!("checking enabled state of {selector}: {error:?}"))
    }

    /// As [`crate::TestApp::poll_visibility`].
    pub async fn poll_visibility(&self, page: &Page, selector: &str, limit: u64, interval: u64) {
        let first = page.0.locator(selector).first();
        poll(&first, true, limit, interval)
            .await
            .expect("checking first match");
    }

    /// As [`crate::TestApp::wait_until_gone`].
    pub async fn wait_until_gone(&self, page: &Page, selector: &str, limit: u64, interval: u64) {
        let first = page.0.locator(selector).first();
        let visible = poll(&first, false, limit, interval)
            .await
            .expect("checking first match");
        assert!(!visible, "{selector} still visible after {limit} ms");
    }

    #[doc(hidden)]
    pub async fn optional_visibility(
        &self,
        page: &Page,
        selector: &str,
        limit: u64,
        interval: u64,
    ) -> Result<bool> {
        poll(&page.0.locator(selector).first(), true, limit, interval).await
    }

    #[doc(hidden)]
    pub async fn sample_visible(&self, page: &Page, selector: &str) -> Result<Option<bool>> {
        Self::locator_visible(&page.0.locator(selector).first())
            .await
            .map(Some)
    }

    #[doc(hidden)]
    pub async fn sample_count(&self, page: &Page, selector: &str) -> Result<Option<i64>> {
        let count = Self::locator_count(&page.0.locator(selector)).await?;
        Ok(Some(count.min(100) as i64))
    }

    #[doc(hidden)]
    pub async fn sample_enabled(&self, page: &Page, selector: &str) -> Result<Option<bool>> {
        let first = page.0.locator(selector).first();
        sample(first.is_enabled()).await.map(Some)
    }

    #[doc(hidden)]
    pub async fn locator_count(locator: &Locator) -> Result<usize> {
        sample(async { Ok(locator.tab.page().count(&locator.selector).await?) }).await
    }

    #[doc(hidden)]
    pub async fn locator_visible(locator: &Locator) -> Result<bool> {
        sample(locator.is_visible()).await
    }

    /// The engine's own lists are complete once a step has its answer.
    #[doc(hidden)]
    pub async fn first_document_signals(tab: &Tab) -> Result<(Option<bool>, Option<bool>)> {
        let logged = |entry: &engine::ConsoleMessage| entry.kind == "log";
        Ok((
            Some(tab.page().console_messages().iter().any(logged)),
            Some(!tab.page().page_errors().is_empty()),
        ))
    }

    #[doc(hidden)]
    pub async fn locator_focused(locator: &Locator) -> Result<bool> {
        Ok(locator.tab.page().is_focused(&locator.selector).await?)
    }

    #[doc(hidden)]
    pub async fn locator_indeterminate(locator: &Locator) -> Result<bool> {
        Ok(locator
            .tab
            .page()
            .is_indeterminate(&locator.selector)
            .await?)
    }

    #[doc(hidden)]
    pub async fn field_locator(tab: &Tab, name: &str) -> Result<Locator> {
        Ok(tab.locator(sample(async { Ok(tab.page().field(name).await?) }).await?))
    }

    /// As [`crate::TestApp::goto_frontend`].
    pub async fn goto_frontend(&self, page: &Page, path: &str) {
        self.goto_frontend_with_options(page, path, None).await;
    }

    /// As [`crate::TestApp::goto_frontend_with_options`].
    pub async fn goto_frontend_with_options(
        &self,
        page: &Page,
        path: &str,
        options: Option<GotoOptions>,
    ) {
        let target = crate::browser::frontend_target(path);
        page.0
            .goto(&target, options)
            .await
            .expect("navigating to frontend");
    }

    #[doc(hidden)]
    pub async fn expect_enabled(locator: &Locator, enabled: bool) -> Result<()> {
        let deadline = Instant::now() + wait_limit();
        let mut last = None;
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            let is_last = left.is_zero();
            match timeout(
                if is_last { wait_limit() } else { left },
                locator.is_enabled(),
            )
            .await
            {
                Ok(Ok(actual)) if actual == enabled => return Ok(()),
                Ok(Ok(_)) => {
                    last = Some(Error::AssertionTimeout(format!(
                        "expected enabled={enabled} for {}",
                        locator.selector
                    )));
                }
                Ok(Err(Error::Timeout(_))) if last.is_some() => {}
                Ok(Err(error)) => last = Some(error),
                Err(_) => {}
            }
            if is_last {
                return Err(last.unwrap_or_else(|| {
                    Error::Timeout(format!(
                        "enabled state read exceeded {} ms",
                        wait_limit().as_millis()
                    ))
                }));
            }
            pause(deadline, INTERVAL).await;
        }
    }

    #[doc(hidden)]
    pub async fn expect_hidden(locator: &Locator) -> Result<()> {
        Self::expect_visibility(locator, false).await
    }

    async fn expect_visibility(locator: &Locator, wanted: bool) -> Result<()> {
        let (wanted_state, other_state) = if wanted {
            ("visible", "hidden")
        } else {
            ("hidden", "visible")
        };
        let deadline = Instant::now() + wait_limit();
        let mut last = format!("still {other_state}");
        loop {
            match Self::locator_visible(locator).await {
                Ok(visible) if visible == wanted => return Ok(()),
                Ok(_) => {}
                Err(Error::Other(error)) if error.contains("strict mode violation") => last = error,
                Err(error) => return Err(error),
            }
            if !pause(deadline, INTERVAL).await {
                return Err(Error::AssertionTimeout(format!(
                    "expected {} to be {wanted_state} within {:?}: {last}",
                    locator.selector,
                    wait_limit()
                )));
            }
        }
    }
}

/// One read, which has five seconds of its own however late it begins.
async fn sample<T>(read: impl Future<Output = Result<T>>) -> Result<T> {
    timeout(wait_limit(), read).await.unwrap_or_else(|_| {
        Err(Error::Timeout(format!(
            "browser read exceeded {} ms",
            wait_limit().as_millis()
        )))
    })
}

/// Wait for the next look at the page. False once the time is over.
async fn pause(deadline: Instant, interval: Duration) -> bool {
    sleep(interval.min(deadline.saturating_duration_since(Instant::now()))).await;
    Instant::now() < deadline
}

/// Look until the element's visibility is `wanted` or the time is over, and give what the last look saw.
async fn poll(locator: &Locator, wanted: bool, limit: u64, interval: u64) -> Result<bool> {
    let deadline = Instant::now() + Duration::from_millis(limit);
    loop {
        let visible = TestApp::locator_visible(locator).await?;
        if visible == wanted
            || Instant::now() >= deadline
            || !pause(deadline, Duration::from_millis(interval)).await
        {
            return Ok(visible);
        }
    }
}

/// A page, whose steps panic when they fail, as [`laravel_browser::Page`]'s do.
#[derive(Debug, Clone)]
pub struct Page(Tab);

impl Page {
    /// Its handle.
    pub const fn playwright(&self) -> &Tab {
        &self.0
    }

    /// Its URL.
    pub fn url(&self) -> String {
        self.0.page().url()
    }

    /// Go to a path of the application.
    pub async fn visit(&self, path: &str) -> &Self {
        let url = format!("{}{path}", self.0.0.url());
        let result = self.0.page().goto(&url).await;
        self.check("visit", &url, result);
        self
    }

    /// Click an element.
    pub async fn click(&self, selector: &str) -> &Self {
        let result = self.0.page().click(selector).await;
        self.check("click", selector, result);
        self
    }

    /// Click the button or link whose accessible name contains `text`.
    pub async fn press(&self, text: &str) -> &Self {
        let result = self.0.page().press(text).await;
        self.check("press", text, result);
        self
    }

    /// Replace the content of a field.
    pub async fn fill(&self, selector: &str, value: &str) -> &Self {
        let result = self.0.page().fill(selector, value).await;
        self.check("fill", selector, result);
        self
    }

    /// The text of an element.
    pub async fn text(&self, selector: &str) -> String {
        let result = self.0.page().text(selector).await;
        self.check("text", selector, result)
    }

    /// Wait until the page shows `text`.
    pub async fn assert_see(&self, text: &str) -> &Self {
        let result = self.0.page().assert_see(text).await;
        self.check("assert_see", text, result);
        self
    }

    /// Wait until the page no longer shows `text`.
    pub async fn assert_dont_see(&self, text: &str) -> &Self {
        let result = self.0.page().assert_dont_see(text).await;
        self.check("assert_dont_see", text, result);
        self
    }

    /// Wait for the page's path.
    pub async fn assert_path(&self, path: &str) -> &Self {
        let result = self.0.page().assert_path(path).await;
        self.check("assert_path", path, result);
        self
    }

    fn check<T>(
        &self,
        action: &str,
        target: &str,
        result: std::result::Result<T, engine::Error>,
    ) -> T {
        result.unwrap_or_else(|error| {
            panic!("{action}({target:?}) failed on {}: {error}", self.url())
        })
    }
}

/// The handle of a page.
#[derive(Debug, Clone)]
pub struct Tab(Arc<Session>);

impl Tab {
    fn page(&self) -> &engine::Page {
        self.0.page()
    }

    /// The elements that `selector` matches.
    pub fn locator(&self, selector: impl AsRef<str>) -> Locator {
        Locator {
            tab: self.clone(),
            selector: selector.as_ref().to_owned(),
        }
    }

    /// The deepest elements that contain `text`, or whose whole text it is.
    pub fn get_by_text(&self, text: &str, exact: bool) -> Locator {
        self.locator(by_text(text, exact))
    }

    /// The current URL.
    pub fn url(&self) -> String {
        self.page().url()
    }

    /// Wait until the URL is one that a glob such as `**/home` matches.
    ///
    /// # Errors
    /// Returns a timeout, or why the glob can't be read.
    pub async fn wait_for_url(
        &self,
        glob: &str,
        options: impl Into<Option<GotoOptions>>,
    ) -> Result<()> {
        let options = options.into().unwrap_or_default();
        let limit = options.timeout.unwrap_or(Duration::from_secs(30));
        let Some(wanted) = url::matcher(glob) else {
            return Err(Error::Other(format!(
                "wait_for_url: invalid glob pattern \"{glob}\""
            )));
        };
        let deadline = Instant::now() + limit;
        while !wanted.is_match(&self.url()) {
            if !pause(deadline, INTERVAL).await {
                return Err(Error::Timeout(format!(
                    "wait_for_url({glob}) timed out after {}ms, current URL: {}",
                    limit.as_millis(),
                    self.url()
                )));
            }
        }
        match options.until {
            Some(until) => self.wait_for_load_state(Some(until)).await,
            None => Ok(()),
        }
    }

    /// Run a script and await its value.
    ///
    /// # Errors
    /// Returns what the script threw, or why the value isn't a `U`.
    pub async fn evaluate<T: Serialize, U: DeserializeOwned>(
        &self,
        script: &str,
        argument: Option<&T>,
    ) -> Result<U> {
        let other = |error: serde_json::Error| Error::Other(error.to_string());
        let argument = argument
            .map(serde_json::to_value)
            .transpose()
            .map_err(other)?;
        let value = self.page().evaluate(script, argument.as_ref()).await?;
        serde_json::from_value(value).map_err(other)
    }

    /// Wait until a script gives something true, in this document or in the ones that follow.
    ///
    /// # Errors
    /// Returns a timeout, or what the script threw.
    pub async fn wait_for_function(
        &self,
        script: &str,
        options: impl Into<Option<WaitForFunctionOptions>>,
    ) -> Result<()> {
        let limit = options
            .into()
            .and_then(|options| options.0)
            .unwrap_or(30_000.0);
        // Playwright waits without end at zero.
        let limit = if limit > 0.0 { limit } else { FOREVER };
        let deadline = Instant::now() + Duration::from_secs_f64(limit / 1000.0);
        // An expression, or a function to call, which is made once for each document. A promise is something true
        // already, as it is for Playwright, which then waits for it and fails as it does.
        let truthy = format!(
            "async () => {{ const key = Symbol.for('laravel_testing.wait.{}'); \
             const keep = value => Object.defineProperty(globalThis, key, {{ value, configurable: true }}); \
             const kept = globalThis[key]; if (kept?.failed) throw kept.failed.error; \
             if (kept?.is_pending !== undefined) return !kept.is_pending; let value = kept?.call; \
             if (!value) {{ let text = {}.trim(); \
             if (/^(async)?\\s*function(\\s|\\()/.test(text)) text = `(${{text}})`; value = (0, eval)(text); \
             if (typeof value === 'function') keep({{ call: value }}) }} \
             if (typeof value === 'function') value = value(undefined); \
             if (!value || !/^(object|function)$/.test(typeof value)) return !!value; \
             const state = {{ is_pending: true }}; keep(state); \
             Promise.resolve(value).then(() => {{ state.is_pending = false }}, error => {{ state.failed = {{ error }} }}); \
             await null; if (state.failed) throw state.failed.error; return !state.is_pending }}",
            WAITS.fetch_add(1, Ordering::Relaxed),
            serde_json::Value::from(script)
        );
        let late = || Error::Timeout(format!("Timeout {limit}ms exceeded."));
        loop {
            match timeout_at(deadline, self.evaluate::<(), bool>(&truthy, None)).await {
                Err(_) => return Err(late()),
                Ok(Ok(true)) => return Ok(()),
                Ok(Ok(false)) => {}
                Ok(Err(error)) if is_replaced(&error) => {}
                Ok(Err(error)) => return Err(error),
            }
            if !pause(deadline, INTERVAL).await {
                return Err(late());
            }
        }
    }

    /// How many milliseconds a navigation without a limit of its own waits from now on, or 0 for no limit.
    #[allow(
        clippy::unused_async,
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss
    )]
    pub async fn set_default_navigation_timeout(&self, milliseconds: f64) {
        // Whole ones, as Playwright takes them.
        let limit = Duration::from_millis(milliseconds as u64);
        self.page().set_navigation_timeout(limit);
    }

    /// Load a URL.
    ///
    /// # Errors
    /// Returns why it didn't load.
    pub async fn goto(
        &self,
        url: &str,
        options: impl Into<Option<GotoOptions>>,
    ) -> Result<Option<Response>> {
        let options = options.into().unwrap_or_default();
        let limit = options
            .timeout
            .unwrap_or_else(|| self.page().navigation_timeout());
        let ready = options.until.unwrap_or(WaitUntil::Load).into();
        let before = self.url();
        self.page().goto_until(url, ready, limit).await?;
        // Another place of the same document answers nothing, nor does an empty one.
        let is_within = url.contains('#') && before.split('#').next() == url.split('#').next();
        Ok((!is_within && self.url().starts_with("http")).then_some(Response(())))
    }

    /// Load the page again.
    ///
    /// # Errors
    /// Returns why it didn't load.
    pub async fn reload(&self, _options: Option<()>) -> Result<Option<Response>> {
        self.page().reload().await?;
        Ok(Some(Response(())))
    }

    /// A step in the history, which answers only when it gives another document.
    async fn travel(
        &self,
        step: impl Future<Output = std::result::Result<(), engine::Error>>,
    ) -> Result<Option<Response>> {
        let mut before = self.began().await?;
        // It was going somewhere already.
        while before.is_none() {
            before = self.began().await?;
        }
        step.await?;
        let is_another = self.began().await? != before && self.url().starts_with("http");
        Ok(is_another.then_some(Response(())))
    }

    /// The moment that tells this document from another, or None when it went away meanwhile.
    async fn began(&self) -> Result<Option<u64>> {
        let origin = self.evaluate::<(), f64>("() => performance.timeOrigin", None);
        match origin.await {
            Ok(origin) => Ok(Some(origin.to_bits())),
            Err(error) if is_replaced(&error) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Go back in the history.
    ///
    /// # Errors
    /// Returns why the page didn't load.
    pub async fn go_back(&self, _options: Option<()>) -> Result<Option<Response>> {
        self.travel(self.page().back()).await
    }

    /// Go forward in the history.
    ///
    /// # Errors
    /// Returns why the page didn't load.
    pub async fn go_forward(&self, _options: Option<()>) -> Result<Option<Response>> {
        self.travel(self.page().forward()).await
    }

    /// Wait until the document is this far.
    ///
    /// # Errors
    /// Returns a timeout.
    pub async fn wait_for_load_state(&self, state: Option<WaitUntil>) -> Result<()> {
        let ready = match state.unwrap_or(WaitUntil::Load) {
            // Playwright's client asks here only whether the document is complete.
            WaitUntil::NetworkIdle => WaitUntil::Load,
            state => state,
        };
        Ok(self.page().wait_until(ready.into()).await?)
    }

    /// The document's title.
    ///
    /// # Errors
    /// Returns why it can't be read.
    pub async fn title(&self) -> Result<String> {
        self.evaluate::<(), _>("() => document.title", None).await
    }

    /// The document's markup, with its type.
    ///
    /// # Errors
    /// Returns why it can't be read.
    pub async fn content(&self) -> Result<String> {
        self.evaluate::<(), _>(
            "() => (document.doctype ? new XMLSerializer().serializeToString(document.doctype) : '') + \
             (document.documentElement?.outerHTML ?? '')",
            None,
        )
        .await
    }

    /// The tab's context.
    ///
    /// # Errors
    /// Never, but Playwright's can.
    pub fn context(&self) -> Result<BrowserContext> {
        Ok(BrowserContext(self.clone()))
    }

    /// A picture of the window or of the whole page.
    ///
    /// # Errors
    /// Returns why Chrome took none.
    pub async fn screenshot(&self, options: ScreenshotOptions) -> Result<Vec<u8>> {
        Ok(self.page().still_screenshot(options.full).await?)
    }
}

/// The answer to a navigation, of which this engine knows only that it came.
#[derive(Debug, Clone, Copy)]
pub struct Response(());

/// The ways of finding elements that a page and a locator share, with the selectors that Playwright gives
/// each one.
macro_rules! finders {
    ($($type:ident),*) => {$(
        #[allow(missing_docs)]
        impl $type {
            pub fn get_by_label(&self, text: &str, exact: bool) -> Locator {
                self.locator(format!("internal:label={}", quoted(text, exact)))
            }
            pub fn get_by_placeholder(&self, text: &str, exact: bool) -> Locator {
                self.locator(format!("internal:attr=[placeholder={}]", quoted(text, exact)))
            }
            pub fn get_by_test_id(&self, id: &str) -> Locator {
                self.locator(format!("internal:testid=[data-testid={}]", quoted(id, true)))
            }
            pub fn get_by_role(&self, role: pw::AriaRole, options: Option<pw::GetByRoleOptions>) -> Locator {
                self.locator(by_role(role, options.unwrap_or_default()))
            }
        }
    )*};
}
finders!(Tab, Locator);

fn quoted(text: &str, exact: bool) -> String {
    let flag = if exact { 's' } else { 'i' };
    format!("{}{flag}", serde_json::Value::from(text))
}

fn by_role(role: pw::AriaRole, options: pw::GetByRoleOptions) -> String {
    use std::fmt::Write as _;
    let mut selector = format!("internal:role={}", role.as_str());
    let mut add = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            write!(selector, "[{name}={value}]").expect("a string takes it");
        }
    };
    let flag = |value: Option<bool>| value.map(|value| value.to_string());
    let escaped = |text: Option<String>| {
        let mark = if options.exact == Some(true) {
            's'
        } else {
            'i'
        };
        text.map(|text| {
            format!(
                "\"{}\"{mark}",
                text.replace('\\', "\\\\").replace('"', "\\\"")
            )
        })
    };
    add("checked", flag(options.checked));
    add("disabled", flag(options.disabled));
    add("selected", flag(options.selected));
    add("expanded", flag(options.expanded));
    add("include-hidden", flag(options.include_hidden));
    add("level", options.level.map(|level| level.to_string()));
    add("name", escaped(options.name.clone()));
    add("description", escaped(options.description.clone()));
    add("pressed", flag(options.pressed));
    selector
}

fn by_text(text: &str, exact: bool) -> String {
    let flag = if exact { 's' } else { 'i' };
    format!("internal:text={}{flag}", serde_json::Value::from(text))
}

/// The elements that a selector matches when a step runs.
#[derive(Debug, Clone)]
pub struct Locator {
    tab: Tab,
    selector: String,
}

impl Locator {
    fn then(&self, step: &str) -> Self {
        Self {
            tab: self.tab.clone(),
            selector: format!("{} >> {step}", self.selector),
        }
    }

    /// Those inside these.
    pub fn locator(&self, selector: impl AsRef<str>) -> Self {
        self.then(selector.as_ref())
    }

    /// The deepest ones inside these that contain `text`, or whose whole text it is.
    pub fn get_by_text(&self, text: &str, exact: bool) -> Self {
        self.then(&by_text(text, exact))
    }

    /// The visible ones.
    pub fn visible(&self) -> Self {
        self.then("visible=true")
    }

    /// One of them, from the end when it is negative.
    pub fn nth(&self, index: i32) -> Self {
        self.then(&format!("nth={index}"))
    }

    /// The first one.
    pub fn first(&self) -> Self {
        self.nth(0)
    }

    /// The last one.
    pub fn last(&self) -> Self {
        self.nth(-1)
    }
}

/// The steps that are one operation of the engine on the locator's selector.
macro_rules! steps {
    ($($name:ident($($argument:ident: $kind:ty),*) -> $value:ty = $step:ident($($given:expr),*);)*) => {
        #[allow(missing_docs, clippy::missing_errors_doc)]
        impl Locator {
            $(pub async fn $name(&self $(, $argument: $kind)*) -> Result<$value> {
                Ok(self.tab.page().$step(&self.selector $(, $given)*).await?)
            })*
        }
    };
}

steps! {
    fill(value: &str, _options: Option<()>) -> () = fill(value);
    clear(_options: Option<()>) -> () = fill("");
    press(keys: &str, _options: Option<()>) -> () = press_key(keys);
    check(_options: Option<()>) -> () = check();
    uncheck(_options: Option<()>) -> () = uncheck();
    hover(_options: Option<()>) -> () = hover();
    focus() -> () = focus();
    select(choices: &[&str]) -> Vec<String> = select(choices);
    inner_text() -> String = text();
    inner_html() -> String = inner_html();
    input_value(_options: Option<()>) -> String = value();
    get_attribute(name: &str) -> Option<String> = attribute(name);
    all_inner_texts() -> Vec<String> = texts();
    set_input_files(file: &std::path::PathBuf, _options: Option<()>) -> () = set_input_files(&[file]);
    is_checked() -> bool = is_checked();
    is_enabled() -> bool = is_enabled();
    is_visible() -> bool = is_visible();
}

impl Locator {
    /// How many there are.
    ///
    /// # Errors
    /// Returns why they can't be read.
    pub async fn count(&self) -> Result<usize> {
        Ok(self.tab.page().count(&self.selector).await?)
    }

    /// Whether it isn't visible, or isn't there.
    ///
    /// # Errors
    /// Returns an error when two match.
    pub async fn is_hidden(&self) -> Result<bool> {
        Ok(!self.is_visible().await?)
    }

    /// Wait until it is visible, hidden, there or gone. For 30 seconds unless told otherwise.
    ///
    /// # Errors
    /// Returns a timeout, or an error when two match.
    pub async fn wait_for(&self, options: impl Into<Option<pw::WaitForOptions>>) -> Result<()> {
        let options = options.into().unwrap_or_default();
        let limit = options.timeout.unwrap_or(30_000.0);
        let deadline = Instant::now() + Duration::from_secs_f64(limit.max(0.0) / 1000.0);
        let state = options.state.unwrap_or(pw::WaitForState::Visible);
        loop {
            let holds = match state {
                pw::WaitForState::Visible => self.is_visible().await?,
                pw::WaitForState::Hidden => self.is_hidden().await?,
                pw::WaitForState::Attached => self.is_attached().await?,
                pw::WaitForState::Detached => !self.is_attached().await?,
                state => return Err(Error::Other(format!("no state {state:?}"))),
            };
            if holds {
                return Ok(());
            }
            // Playwright waits without end at zero.
            if limit > 0.0 && Instant::now() >= deadline {
                return Err(Error::Timeout(format!(
                    "Timeout {limit}ms exceeded, waiting for {} to be {state:?}",
                    self.selector
                )));
            }
            sleep(INTERVAL).await;
        }
    }

    async fn is_attached(&self) -> Result<bool> {
        match self.count().await? {
            0 => Ok(false),
            1 => Ok(true),
            count => Err(Error::Other(format!(
                "strict mode violation: {} resolved to {count} elements",
                self.selector
            ))),
        }
    }

    /// Whether it is disabled.
    ///
    /// # Errors
    /// Returns a timeout when nothing matches.
    pub async fn is_disabled(&self) -> Result<bool> {
        Ok(!self.is_enabled().await?)
    }

    /// Its text with that of all it contains.
    ///
    /// # Errors
    /// Returns a timeout when nothing matches.
    pub async fn text_content(&self) -> Result<Option<String>> {
        Ok(Some(self.tab.page().text_content(&self.selector).await?))
    }

    /// A picture of it.
    ///
    /// # Errors
    /// Returns why Chrome took none.
    pub async fn screenshot(&self, _options: Option<()>) -> Result<Vec<u8>> {
        Ok(self.tab.page().screenshot_element(&self.selector).await?)
    }

    /// Click it.
    ///
    /// # Errors
    /// Returns why it can't be clicked.
    pub async fn click(&self, options: impl Into<Option<ClickOptions>>) -> Result<()> {
        let click = options.into().unwrap_or_default().0;
        Ok(self.tab.page().click_with(&self.selector, &click).await?)
    }

    /// Click it twice.
    ///
    /// # Errors
    /// Returns why it can't be clicked.
    pub async fn dblclick(&self, options: impl Into<Option<ClickOptions>>) -> Result<()> {
        self.click(options.into().unwrap_or_default().click_count(2))
            .await
    }

    /// Type into it, letter by letter.
    ///
    /// # Errors
    /// Returns why it can't be typed into.
    pub async fn press_sequentially(
        &self,
        text: &str,
        options: impl Into<Option<PressSequentiallyOptions>>,
    ) -> Result<()> {
        let page = self.tab.page();
        let pause = options.into().unwrap_or_default().0;
        if pause.is_zero() {
            page.type_text(&self.selector, text).await?;
        } else {
            page.type_slowly(&self.selector, text, pause).await?;
        }
        Ok(())
    }
}

/// An assertion about a locator, which waits five seconds unless told otherwise.
#[derive(Debug)]
pub struct Expectation {
    locator: Locator,
    limit: Duration,
}

/// Assert something about `locator`.
pub fn expect(locator: Locator) -> Expectation {
    Expectation {
        locator,
        limit: wait_limit(),
    }
}

impl Expectation {
    /// Wait this long.
    #[must_use]
    pub const fn with_timeout(mut self, limit: Duration) -> Self {
        self.limit = limit;
        self
    }

    /// Nothing: the engine looks more often.
    #[must_use]
    pub const fn with_poll_interval(self, _interval: Duration) -> Self {
        self
    }

    /// Wait until it is visible.
    ///
    /// # Errors
    /// Returns a timeout, or an error as soon as two match.
    pub async fn to_be_visible(self) -> Result<()> {
        let Locator { tab, selector } = &self.locator;
        // The engine waits its own 5 seconds inside the page, and through two matches, which one of them can't have.
        if self.limit == Duration::from_secs(5) && selector.ends_with(">> nth=0") {
            return Ok(tab.page().assert_visibility(selector, true).await?);
        }
        self.holds("be visible", async || self.locator.is_visible().await)
            .await
    }

    /// Wait until it is hidden, or isn't there.
    ///
    /// # Errors
    /// Returns a timeout, or an error as soon as two match.
    pub async fn to_be_hidden(self) -> Result<()> {
        self.holds("be hidden", async || self.locator.is_hidden().await)
            .await
    }

    /// Wait until its text contains `text`, whatever the spaces.
    ///
    /// # Errors
    /// Returns a timeout, or an error as soon as two match.
    pub async fn to_contain_text(self, text: &str) -> Result<()> {
        let plain = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
        let wanted = plain(text);
        self.holds(&format!("contain {text:?}"), async || {
            Ok(plain(&self.locator.inner_text().await?).contains(&wanted))
        })
        .await
    }

    async fn holds(&self, what: &str, check: impl AsyncFn() -> Result<bool>) -> Result<()> {
        let deadline = Instant::now() + self.limit;
        while !check().await? {
            if Instant::now() >= deadline {
                return Err(Error::AssertionTimeout(format!(
                    "expected {} to {what} within {:?}",
                    self.locator.selector, self.limit
                )));
            }
            sleep(INTERVAL).await;
        }
        Ok(())
    }
}

/// The desktop that [`TestApp::pest_desktop`] set up.
#[derive(Debug, Clone)]
pub struct Desktop(Tab);

impl Desktop {
    /// Change the time zone, the one command that translated code sends.
    ///
    /// # Errors
    /// Returns the engine's error when Chrome doesn't know the zone.
    pub async fn send(&self, method: &str, params: Option<serde_json::Value>) -> Result<()> {
        let zone = params
            .as_ref()
            .and_then(|params| params["timezoneId"].as_str());
        match (method, zone) {
            ("Emulation.setTimezoneOverride", Some(zone)) => {
                Ok(self.0.page().set_timezone(zone).await?)
            }
            _ => Err(Error::Other(format!(
                "the direct engine doesn't send {method}"
            ))),
        }
    }
}

/// A button of the mouse.
#[derive(Debug, Clone, Copy)]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A key held during a click.
#[derive(Debug, Clone, Copy)]
pub enum KeyboardModifier {
    Alt,
    Control,
    ControlOrMeta,
    Meta,
    Shift,
}

/// How to click.
#[derive(Debug, Clone, Default)]
pub struct ClickOptions(engine::Click);

#[allow(missing_docs)]
impl ClickOptions {
    pub fn builder() -> Self {
        Self::default()
    }
    #[must_use]
    pub fn build(self) -> Self {
        self
    }
    #[must_use]
    pub const fn force(mut self, force: bool) -> Self {
        self.0.force = force;
        self
    }
    #[must_use]
    pub fn click_count(mut self, count: u32) -> Self {
        self.0.count = u8::try_from(count).unwrap_or(u8::MAX);
        self
    }
    #[must_use]
    pub const fn button(mut self, button: MouseButton) -> Self {
        self.0.button = match button {
            MouseButton::Left => engine::Button::Left,
            MouseButton::Right => engine::Button::Right,
            MouseButton::Middle => engine::Button::Middle,
        };
        self
    }
    #[must_use]
    pub fn modifiers(mut self, modifiers: Vec<KeyboardModifier>) -> Self {
        let name = |modifier| match modifier {
            KeyboardModifier::Alt => "Alt",
            KeyboardModifier::Shift => "Shift",
            KeyboardModifier::Meta => "Meta",
            KeyboardModifier::ControlOrMeta if cfg!(target_os = "macos") => "Meta",
            KeyboardModifier::Control | KeyboardModifier::ControlOrMeta => "Control",
        };
        self.0.modifiers = modifiers.into_iter().map(name).collect();
        self
    }
}

/// How to type.
#[derive(Debug, Clone, Default)]
pub struct PressSequentiallyOptions(Duration);

#[allow(missing_docs)]
impl PressSequentiallyOptions {
    pub fn builder() -> Self {
        Self::default()
    }
    #[must_use]
    pub const fn build(self) -> Self {
        self
    }
    #[must_use]
    pub fn delay(self, milliseconds: f64) -> Self {
        Self(Duration::from_secs_f64(milliseconds / 1000.0))
    }
}

/// How long to wait for a script.
#[derive(Debug, Clone, Default)]
pub struct WaitForFunctionOptions(Option<f64>);

impl WaitForFunctionOptions {
    /// Up to so many milliseconds.
    #[must_use]
    pub const fn timeout(self, milliseconds: f64) -> Self {
        Self(Some(milliseconds))
    }
}

/// How far a document has to load.
#[derive(Debug, Clone, Copy)]
pub enum WaitUntil {
    Load,
    DomContentLoaded,
    NetworkIdle,
    Commit,
}

impl From<WaitUntil> for engine::Ready {
    fn from(until: WaitUntil) -> Self {
        match until {
            WaitUntil::Load => Self::Load,
            WaitUntil::DomContentLoaded => Self::DomContentLoaded,
            WaitUntil::NetworkIdle => Self::NetworkIdle,
            WaitUntil::Commit => Self::Commit,
        }
    }
}

/// How to load a URL.
#[derive(Debug, Clone, Default)]
pub struct GotoOptions {
    timeout: Option<Duration>,
    until: Option<WaitUntil>,
}

#[allow(missing_docs)]
impl GotoOptions {
    pub fn new() -> Self {
        Self::default()
    }
    #[must_use]
    pub const fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }
    #[must_use]
    pub const fn wait_until(mut self, until: WaitUntil) -> Self {
        self.until = Some(until);
        self
    }
}

/// The options of a page's picture. Its other three have one value each, the one Pest asks for.
#[derive(Debug, Clone, Default)]
pub struct ScreenshotOptions {
    full: bool,
}

/// One pixel for each of CSS.
#[derive(Debug, Clone, Copy)]
pub enum Scale {
    Css,
}

/// No caret in the fields.
#[derive(Debug, Clone, Copy)]
pub enum Caret {
    Hide,
}

/// Animations at their end.
#[derive(Debug, Clone, Copy)]
pub enum Animations {
    Disabled,
}

#[allow(missing_docs)]
impl ScreenshotOptions {
    pub fn builder() -> Self {
        Self::default()
    }
    #[must_use]
    pub const fn build(self) -> Self {
        self
    }
    #[must_use]
    pub const fn full_page(self, full: bool) -> Self {
        Self { full }
    }
    #[must_use]
    pub const fn scale(self, _scale: Scale) -> Self {
        self
    }
    #[must_use]
    pub const fn caret(self, _caret: Caret) -> Self {
        self
    }
    #[must_use]
    pub const fn animations(self, _animations: Animations) -> Self {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::limit_waits;
    use axum::{Router, http::HeaderMap, response::Html, routing::get};

    fn app(url: &str, case_id: Option<&str>) -> TestApp {
        TestApp::new(crate::TestApp {
            fixture_dir: None,
            url: url.to_owned(),
            served: std::sync::OnceLock::new(),
            case_id: case_id.map(str::to_owned),
            browser: Arc::default(),
            apart: crate::Apart::default(),
            http: std::sync::OnceLock::new(),
            effects: crate::Effects::External,
        })
    }

    async fn serve() -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let router = Router::new().route(
            "/",
            get(|headers: HeaderMap| async move {
                let case = headers
                    .get("x-laravel-test-case")
                    .map_or("none", |case| case.to_str().unwrap());
                let seen = headers.contains_key("cookie");
                Html(format!(
                    "<p id=case>{case} {seen}</p><script>document.cookie='seen=1'</script>"
                ))
            }),
        );
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn the_tests_of_a_pool_keep_their_case_and_their_cookies() {
        let url = serve().await;
        let (a, b, plain) = (app(&url, Some("a")), app(&url, Some("b")), app(&url, None));
        let pages = tokio::join!(a.visit("/"), b.visit("/"), plain.visit("/"));
        assert_eq!(pages.0.text("#case").await, "a false");
        assert_eq!(pages.1.text("#case").await, "b false");
        assert_eq!(pages.2.text("#case").await, "none false");
        pages.0.visit("/").await;
        assert_eq!(pages.0.text("#case").await, "a true");
    }

    #[tokio::test]
    async fn an_element_that_never_shows_fails_at_the_limit_of_the_case() {
        let url = serve().await;
        let app = app(&url, None);
        let page = app.visit("/").await;
        let absent = page.playwright().get_by_text("Absent", false).first();
        let limited = limit_waits(200);
        let started = Instant::now();
        let shown = TestApp::expect_visibility(&absent, true).await;
        drop(limited);
        assert!(
            matches!(shown, Err(Error::AssertionTimeout(_))),
            "{shown:?}"
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[tokio::test]
    async fn a_check_that_never_holds_says_so_after_five_seconds() {
        let url = serve().await;
        let app = app(&url, None);
        let page = app.visit("/").await;
        let started = Instant::now();
        let shown = expect(page.playwright().get_by_text("Absent", false).first()).to_be_visible();
        let never = page.playwright().wait_for_function(
            "() => false",
            WaitForFunctionOptions::default().timeout(5000.0),
        );
        let (shown, never) = tokio::join!(shown, never);
        assert!(
            matches!(shown, Err(Error::AssertionTimeout(_))),
            "{shown:?}"
        );
        assert!(matches!(never, Err(Error::Timeout(_))), "{never:?}");
        assert!(started.elapsed() < Duration::from_secs(7));
    }
}
