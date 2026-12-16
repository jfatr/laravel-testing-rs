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
}
