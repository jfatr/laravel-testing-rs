/// How often an assertion looks at the page again. Playwright's Rust client waits 100 ms.
const POLL_INTERVAL: std::time::Duration = std::time::Duration::from_millis(10);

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
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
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
