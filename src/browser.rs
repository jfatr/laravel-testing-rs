/// How often an assertion looks at the page again. Playwright's Rust client waits 100 ms.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

/// How long an assertion of a page waits: `pest()->browser()->timeout()` of the project, or Pest's 5 seconds.
static WAIT_LIMIT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(5000);

thread_local! {
    /// The limit of `Playwright::usingTimeout()`: only of the case of this thread, since others run beside it.
    static OWN_LIMIT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Every translated case of a project with its own limit begins here.
#[doc(hidden)]
pub fn set_wait_limit(milliseconds: u64) {
    WAIT_LIMIT.store(milliseconds, std::sync::atomic::Ordering::Relaxed);
}

#[doc(hidden)]
pub fn wait_limit() -> std::time::Duration {
    std::time::Duration::from_millis(
        OWN_LIMIT
            .get()
            .unwrap_or_else(|| WAIT_LIMIT.load(std::sync::atomic::Ordering::Relaxed)),
    )
}

/// `Playwright::usingTimeout()`: another limit until this value goes.
#[doc(hidden)]
#[must_use]
pub struct Limited(Option<u64>);

#[doc(hidden)]
pub fn limit_waits(milliseconds: u64) -> Limited {
    Limited(OWN_LIMIT.replace(Some(milliseconds)))
}

impl Drop for Limited {
    fn drop(&mut self) {
        OWN_LIMIT.set(self.0);
    }
}

/// `Page::assert_path` of laravel-browser, with the limit of the project.
#[doc(hidden)]
pub async fn assert_path_within_limit(page: &laravel_browser::Page, path: &str) {
    let deadline = std::time::Instant::now() + wait_limit();
    loop {
        let url = page.url();
        let rest = url.split_once("://").map_or(url.as_str(), |(_, rest)| rest);
        let at = rest.find('/').map_or("/", |start| &rest[start..]);
        let at = at.split(['?', '#']).next().unwrap_or_default();
        if at == path {
            return;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "Expected page path to be '{path}', but the URL was '{url}' after {:?}",
            wait_limit()
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// The URL of a relative path of the configured frontend.
pub(crate) fn frontend_target(path: &str) -> String {
    let base = std::env::var("PEST_FRONTEND_URL")
        .expect("set PEST_FRONTEND_URL to the running frontend origin");
    let base = base.trim_end_matches('/');
    let host = base
        .strip_prefix("http://")
        .or_else(|| base.strip_prefix("https://"))
        .expect("expected an HTTP(S) frontend origin");
    assert!(
        !host.is_empty()
            && !host.contains(['/', '?', '#', '@', '\\'])
            && !host.chars().any(char::is_whitespace),
        "invalid PEST_FRONTEND_URL origin"
    );
    assert!(path.starts_with('/') && !path.starts_with("//") && !path.contains('\\'));
    format!("{base}{path}")
}

impl crate::TestApp {
    /// Check visibility on the current page without starting a second browser.
    pub async fn assert_visibility(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
        visible: bool,
    ) {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(async move {
            if !visible {
                return Self::expect_hidden(&handle.locator(target.as_str())).await;
            }
            // Pest retries failed expectations, including transient duplicate
            // matches while a toast and the final status share their text.
            // Keep the strict locator and a single deadline for all attempts.
            let deadline = std::time::Instant::now() + wait_limit();
            loop {
                let check = laravel_browser::playwright_rs::expect(handle.locator(target.as_str()))
                    .with_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .with_poll_interval(POLL_INTERVAL);
                match check.to_be_visible().await {
                    Err(error)
                        if error.to_string().contains("strict mode violation")
                            && std::time::Instant::now() < deadline =>
                    {
                        tokio::time::sleep(POLL_INTERVAL).await;
                    }
                    result => break result,
                }
            }
        })
        .await
        .unwrap_or_else(|error| {
            panic!(
                "expected visible={visible} for {selector} at {}: {error:?}",
                page.url()
            )
        });
    }

    /// Wait for the requested state on the same Playwright page as the next action.
    pub async fn assert_enabled(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
        enabled: bool,
    ) {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(async move {
            Self::expect_enabled(&handle.locator(target.as_str()), enabled).await
        })
        .await
        .unwrap_or_else(|error| {
            panic!(
                "expected enabled={enabled} for {selector} at {}: {error:?}",
                page.url()
            )
        });
    }

    /// Evaluate only the requested branch of a generated wait predicate.
    pub async fn first_visible(&self, page: &laravel_browser::Page, selector: &str) -> bool {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(async move {
            Self::locator_visible(&handle.locator(target.as_str()).first()).await
        })
        .await
        .unwrap_or_else(|error| panic!("checking visibility of {selector}: {error:?}"))
    }

    pub async fn first_enabled(&self, page: &laravel_browser::Page, selector: &str) -> bool {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(
            async move { handle.locator(target.as_str()).first().is_enabled().await },
        )
        .await
        .unwrap_or_else(|error| panic!("checking enabled state of {selector}: {error:?}"))
    }

    /// Poll the first locator without consuming the final strict assertion.
    pub async fn poll_visibility(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
        timeout_ms: u64,
        interval_ms: u64,
    ) {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(async move {
            use std::time::Duration;
            Self::poll_first(
                &handle.locator(target.as_str()),
                true,
                Duration::from_millis(timeout_ms),
                Duration::from_millis(interval_ms),
            )
            .await;
        })
        .await;
    }

    /// Match a do/while probe, checking the clock between reads.
    pub async fn wait_until_gone(
        &self,
        page: &laravel_browser::Page,
        selector: &str,
        timeout_ms: u64,
        interval_ms: u64,
    ) {
        let handle = page.playwright().clone();
        let target = selector.to_owned();
        laravel_browser::run(async move {
            use std::time::Duration;
            let found = Self::poll_first(
                &handle.locator(target.as_str()),
                false,
                Duration::from_millis(timeout_ms),
                Duration::from_millis(interval_ms),
            )
            .await;
            assert!(found, "{target} still visible after {timeout_ms} ms");
        })
        .await;
    }

    /// Keep the existing browser context when switching frontend routes.
    pub async fn goto_frontend(&self, page: &laravel_browser::Page, path: &str) {
        self.goto_frontend_with_options(page, path, None).await;
    }

    /// Navigate on the current tab with the requested Playwright load state and timeout.
    ///
    /// # Panics
    /// Panics if the configured frontend origin or relative path is invalid or navigation fails.
    pub async fn goto_frontend_with_options(
        &self,
        page: &laravel_browser::Page,
        path: &str,
        options: Option<laravel_browser::playwright_rs::protocol::GotoOptions>,
    ) {
        let target = frontend_target(path);
        let handle = page.playwright().clone();
        laravel_browser::run(async move { handle.goto(&target, options).await.map(drop) })
            .await
            .expect("navigating to frontend");
    }
}

#[cfg(test)]
mod limits {
    use super::{limit_waits, wait_limit};

    #[test]
    fn a_limit_is_of_the_thread_that_sets_it() {
        let limited = limit_waits(20);
        assert_eq!(wait_limit().as_millis(), 20);
        let other = std::thread::spawn(wait_limit).join().unwrap();
        assert_eq!(other.as_millis(), 5000);
        drop(limited);
        assert_eq!(wait_limit().as_millis(), 5000);
    }
}
