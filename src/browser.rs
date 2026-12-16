impl crate::TestApp {
    /// Check visibility on the current page without starting a second browser.
    pub async fn assert_visibility(
        &self,
        page: &laravel_browser::Page,
        selector: &'static str,
        visible: bool,
    ) {
        let handle = page.playwright().clone();
        laravel_browser::run(async move {
            let check = laravel_browser::playwright_rs::expect(handle.locator(selector));
            let check = if visible { check } else { check.not() };
            check.to_be_visible().await
        })
        .await
        .unwrap_or_else(|error| {
            panic!("expected visible={visible} for {selector} at {}: {error:?}", page.url())
        });
    }

    /// Wait for the requested state on the same Playwright page as the next action.
    pub async fn assert_enabled(
        &self,
        page: &laravel_browser::Page,
        selector: &'static str,
        enabled: bool,
    ) {
        let handle = page.playwright().clone();
        laravel_browser::run(async move {
            let check = laravel_browser::playwright_rs::expect(handle.locator(selector));
            if enabled {
                check.to_be_enabled().await
            } else {
                check.to_be_disabled().await
            }
        })
        .await
        .unwrap_or_else(|error| {
            panic!("expected enabled={enabled} for {selector} at {}: {error:?}", page.url())
        });
    }

    /// Poll the first locator without consuming the final strict assertion.
    pub async fn poll_visibility(
        &self,
        page: &laravel_browser::Page,
        selector: &'static str,
        timeout_ms: u64,
        interval_ms: u64,
    ) {
        let handle = page.playwright().clone();
        laravel_browser::run(async move {
            use std::time::{Duration, Instant};
            let deadline = Instant::now() + Duration::from_millis(timeout_ms);
            let delay = Duration::from_millis(interval_ms);
            while Instant::now() < deadline {
                if handle.locator(selector).first().is_visible().await
                    .expect("reading the first matching element")
                {
                    break;
                }
                tokio::time::sleep(delay).await;
            }
        }).await;
    }
}
