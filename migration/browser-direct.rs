// What the engine does in one step, and takes the driver several over Playwright.
async fn browser_select(field: pw::Locator, choices: &[&str]) -> laravel_browser::playwright_rs::Result<Vec<String>> {
    field.select(choices).await
}
